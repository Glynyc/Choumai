//! Downloads cached VNDB images from t.vndb.org into `<data>/images/<kind>/<id>.<ext>`,
//! at most 4 at a time. Only images the cache asks for (covers, character
//! images, release package fronts); never screenshots.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use futures_util::stream::{self, StreamExt};

use crate::db::{vndb_cache, Db};
use crate::net::Net;
use crate::error::{AppError, AppResult};

pub const CONCURRENCY: usize = 4;

/// `cv12345` → `cv`; anything unexpected → `other`.
fn kind(id: &str) -> &str {
    let k = id.trim_end_matches(|c: char| c.is_ascii_digit());
    if !k.is_empty() && k.len() <= 3 && k.chars().all(|c| c.is_ascii_lowercase()) { k } else { "other" }
}

/// Where an image lives on disk. IDs are validated, so paths can't escape `images/`.
pub fn local_path(images_dir: &Path, id: &str, url: &str) -> Option<PathBuf> {
    let digits = id.trim_start_matches(|c: char| c.is_ascii_lowercase());
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) || digits.len() == id.len() {
        return None;
    }
    let ext = match url.rsplit('.').next().map(str::to_ascii_lowercase).as_deref() {
        Some("png") => "png",
        Some("webp") => "webp",
        _ => "jpg",
    };
    Some(images_dir.join(kind(id)).join(format!("{id}.{ext}")))
}

fn allowed_url(url: &str) -> bool {
    url.starts_with("https://t.vndb.org/")
}

/// Points cached image rows at `images_dir` (the data folder may have moved, or
/// was stored with `..` before 3a's fix) and forgets files that are gone, so
/// they're downloaded again. Returns how many rows changed.
pub fn repair_paths(db: &Db, images_dir: &Path) -> AppResult<usize> {
    db.with(|c| {
        let rows: Vec<(String, String, String)> = c
            .prepare("SELECT id, url, local_path FROM vndb_images WHERE local_path IS NOT NULL")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        let mut changed = 0;
        for (id, url, stored) in rows {
            let want = local_path(images_dir, &id, &url);
            let new = want.filter(|p| p.is_file()).map(|p| p.to_string_lossy().into_owned());
            if new.as_deref() != Some(stored.as_str()) {
                c.execute("UPDATE vndb_images SET local_path = ?2 WHERE id = ?1", rusqlite::params![id, new])?;
                changed += 1;
            }
        }
        Ok(changed)
    })
}

/// Downloads everything `images_to_download` lists. Returns how many succeeded.
/// Individual failures are logged and retried on the next refresh.
pub async fn download_pending(
    net: &Net,
    db: &Db,
    images_dir: &Path,
    cancel: Arc<AtomicBool>,
    progress: &mut (dyn FnMut(usize, usize) + Send),
) -> AppResult<usize> {
    let pending = db.with(|c| vndb_cache::images_to_download(c))?;
    let total = pending.len();

    let mut results = stream::iter(pending)
        .map(|(id, url)| {
            let net = net.clone();
            let cancel = cancel.clone();
            async move {
                if cancel.load(Ordering::Relaxed) {
                    return (id, Err("cancelled".to_string()));
                }
                let Some(path) = local_path(images_dir, &id, &url) else { return (id, Err("bad image id".into())) };
                if !allowed_url(&url) {
                    return (id, Err(format!("unexpected image host: {url}")));
                }
                (id, fetch_to(&net, &url, &path).await.map(|_| path))
            }
        })
        .buffer_unordered(CONCURRENCY);

    let (mut done, mut ok) = (0, 0);
    while let Some((id, res)) = results.next().await {
        done += 1;
        match res {
            Ok(path) => {
                db.with(|c| vndb_cache::set_image_path(c, &id, &path.to_string_lossy()))?;
                ok += 1;
            }
            Err(e) if e == "cancelled" => {}
            Err(e) => {
                eprintln!("[choumai] image {id}: {e}");
                db.with(|c| vndb_cache::set_image_error(c, &id, &e))?;
            }
        }
        progress(done, total);
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(AppError::Cancelled);
    }
    Ok(ok)
}

async fn fetch_to(net: &Net, url: &str, path: &Path) -> Result<(), String> {
    let r = net.send(|c| c.get(url)).await?;
    if !r.status().is_success() {
        return Err(format!("HTTP {}", r.status()));
    }
    let bytes = r.bytes().await.map_err(|e| crate::net::describe(&e))?;
    if bytes.is_empty() {
        return Err("empty response".into());
    }
    let dir = path.parent().ok_or("no parent")?;
    tokio::fs::create_dir_all(dir).await.map_err(|e| e.to_string())?;
    // Write then rename, so a half-downloaded file is never used.
    let tmp = path.with_extension("part");
    tokio::fs::write(&tmp, &bytes).await.map_err(|e| e.to_string())?;
    tokio::fs::rename(&tmp, path).await.map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repair_rewrites_messy_paths_and_drops_missing_files() {
        let d = tempfile::tempdir().unwrap();
        let images = d.path().join("images");
        std::fs::create_dir_all(images.join("cv")).unwrap();
        std::fs::write(images.join("cv/cv1.jpg"), b"jpg").unwrap();
        let db = Db::open_in_memory();
        db.with(|c| {
            let messy = d.path().join("x/../images/cv/cv1.jpg");
            c.execute(
                "INSERT INTO vndb_images (id, url, local_path) VALUES ('cv1', 'https://t.vndb.org/cv/01/1.jpg', ?1),
                   ('cv2', 'https://t.vndb.org/cv/02/2.jpg', '/gone/cv2.jpg')",
                [messy.to_string_lossy()],
            )?;
            Ok(())
        })
        .unwrap();
        assert_eq!(repair_paths(&db, &images).unwrap(), 2);
        let paths: Vec<Option<String>> = db
            .with(|c| Ok(c.prepare("SELECT local_path FROM vndb_images ORDER BY id")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?))
            .unwrap();
        assert_eq!(paths, vec![Some(images.join("cv").join("cv1.jpg").to_string_lossy().into_owned()), None]);
        assert_eq!(repair_paths(&db, &images).unwrap(), 0, "idempotent");
    }

    #[test]
    fn paths_stay_inside_images_dir() {
        let d = Path::new("/data/images");
        assert_eq!(local_path(d, "cv123", "https://t.vndb.org/cv/23/123.jpg").unwrap(), d.join("cv/cv123.jpg"));
        assert_eq!(local_path(d, "ch9", "https://t.vndb.org/ch/09/9.png").unwrap(), d.join("ch/ch9.png"));
        assert!(local_path(d, "../x1", "u").is_none());
        assert!(local_path(d, "cv", "u").is_none());
        assert!(local_path(d, "123", "u").is_none());
        assert!(allowed_url("https://t.vndb.org/cv/1.jpg"));
        assert!(!allowed_url("http://t.vndb.org/cv/1.jpg"));
        assert!(!allowed_url("https://evil.example/cv/1.jpg"));
    }
}
