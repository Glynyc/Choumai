// Demo library for development ("Load demo library" in Settings → Developer).
// All titles, studios, descriptions, VNDB-style IDs (v9xxxx) and /fake/vn/...
// paths are invented. Nothing here refers to real visual novels or files.

export interface SeedInstall {
  name: string;
  exePath: string;
  runner: "native" | "wine" | "umu";
  japaneseLocale?: boolean;
  separatePrefix?: boolean;
  archived?: boolean;
  default?: boolean;
  playtimeMinutes: number;
  sessions: number;
  lastPlayedDaysAgo: number | null;
}

export interface SeedGame {
  title: string;
  originalTitle?: string;
  vndbId?: string;
  developer?: string;
  releaseDate?: string;
  lengthMinutes?: number;
  rating?: number;
  description?: string;
  tags: string[];
  labels: string[];
  olang?: string;
  notes?: string;
  installs: SeedInstall[];
}

const exe = (folder: string, file: string) => `/fake/vn/${folder}/${file}`;

export const demoLibrary: SeedGame[] = [
  {
    title: "Lanterns Over Hoshimi Bay",
    originalTitle: "星見湾のランタン",
    vndbId: "v90001",
    developer: "Studio Kumorin",
    releaseDate: "2019-07-12",
    lengthMinutes: 2400,
    rating: 84,
    olang: "ja",
    description:
      "Every summer the fishermen of Hoshimi Bay float paper lanterns for those lost at sea. This year, one lantern drifts back to shore with a letter inside, addressed to you.\n\nA slow, gentle story about memory, small towns and the people who stay behind.",
    tags: ["Drama", "Summer", "Coastal Town", "Slice of Life"],
    labels: ["Finished", "Favourites"],
    installs: [
      {
        name: "English Steam release",
        exePath: exe("Lanterns Over Hoshimi Bay (EN)", "Lanterns.exe"),
        runner: "umu",
        default: true,
        playtimeMinutes: 2100,
        sessions: 24,
        lastPlayedDaysAgo: 12,
      },
      {
        name: "Japanese DL edition",
        exePath: exe("星見湾のランタン", "hoshimi.exe"),
        runner: "wine",
        japaneseLocale: true,
        separatePrefix: true,
        playtimeMinutes: 610,
        sessions: 7,
        lastPlayedDaysAgo: 30,
      },
    ],
  },
  {
    title: "Clockwork Requiem",
    originalTitle: "機械仕掛けのレクイエム",
    vndbId: "v90002",
    developer: "Ashgrove Works",
    releaseDate: "2021-02-26",
    lengthMinutes: 3600,
    rating: 79,
    olang: "ja",
    description:
      "In a city where time is rationed, a clocksmith's apprentice finds a pocket watch that runs backwards. A mystery told across three timelines.",
    tags: ["Mystery", "Steampunk", "Time Loop", "Multiple Endings"],
    labels: ["Playing"],
    installs: [
      {
        name: "Clockwork Requiem",
        exePath: exe("Clockwork Requiem", "launcher.exe"),
        runner: "wine",
        japaneseLocale: true,
        separatePrefix: true,
        playtimeMinutes: 845,
        sessions: 9,
        lastPlayedDaysAgo: 1,
      },
    ],
  },
  {
    title: "Petals of the Last Spring",
    vndbId: "v90003",
    developer: "Hanamichi Soft",
    releaseDate: "2016-04-01",
    lengthMinutes: 1500,
    rating: 72,
    olang: "ja",
    description:
      "A graduating class, a cherry tree scheduled to be cut down, and thirty days to save it. A light school romance with a bittersweet core.",
    tags: ["Romance", "School", "Seasonal"],
    labels: ["Finished"],
    installs: [
      {
        name: "Original release",
        exePath: exe("Petals (old)", "petals.exe"),
        runner: "wine",
        archived: true,
        playtimeMinutes: 900,
        sessions: 10,
        lastPlayedDaysAgo: 400,
      },
      {
        name: "Remastered",
        exePath: exe("Petals of the Last Spring HD", "Petals.exe"),
        runner: "umu",
        playtimeMinutes: 420,
        sessions: 4,
        lastPlayedDaysAgo: 140,
      },
    ],
  },
  {
    title: "Static Signal",
    vndbId: "v90004",
    developer: "Nullpoint",
    releaseDate: "2023-10-31",
    lengthMinutes: 480,
    rating: 81,
    olang: "en",
    description:
      "A late-night radio host starts receiving calls from listeners who claim to be calling from next week. Short, tense, and best played in one sitting.",
    tags: ["Horror", "Psychological", "Kinetic Novel"],
    labels: ["Finished", "Favourites"],
    installs: [
      {
        name: "Linux build",
        exePath: exe("Static Signal", "StaticSignal.x86_64"),
        runner: "native",
        playtimeMinutes: 412,
        sessions: 3,
        lastPlayedDaysAgo: 40,
      },
    ],
  },
  {
    title: "Moonlit Tea House",
    originalTitle: "月下茶房",
    vndbId: "v90005",
    developer: "Yuzuki Room",
    releaseDate: "2018-11-09",
    lengthMinutes: 900,
    rating: 68,
    olang: "ja",
    description:
      "Running a tea house that only opens on nights with a full moon. Customers include a retired fox spirit and a very lost tanuki.",
    tags: ["Slice of Life", "Iyashikei", "Cafe"],
    labels: ["Backlog"],
    installs: [
      {
        name: "月下茶房",
        exePath: exe("月下茶房", "gekka.exe"),
        runner: "umu",
        japaneseLocale: true,
        playtimeMinutes: 0,
        sessions: 0,
        lastPlayedDaysAgo: null,
      },
    ],
  },
  {
    title: "Ninefold Crown",
    vndbId: "v90006",
    developer: "Ashgrove Works",
    releaseDate: "2024-06-14",
    lengthMinutes: 4800,
    rating: 86,
    olang: "ja",
    description:
      "Nine heirs, one throne, and a coronation ritual that has never ended without a funeral. A political fantasy with branching alliances.",
    tags: ["Fantasy", "Politics", "Branching Plot", "Nakige"],
    labels: ["Playing", "Favourites"],
    installs: [
      {
        name: "English Steam release",
        exePath: exe("Ninefold Crown", "Ninefold.exe"),
        runner: "umu",
        playtimeMinutes: 1500,
        sessions: 16,
        lastPlayedDaysAgo: 0,
      },
      {
        name: "Japanese limited edition",
        exePath: exe("九重の冠", "kokonoe.exe"),
        runner: "umu",
        japaneseLocale: true,
        separatePrefix: true,
        playtimeMinutes: 480,
        sessions: 6,
        lastPlayedDaysAgo: 9,
      },
      {
        name: "Trial",
        exePath: exe("Ninefold Crown Trial", "trial.exe"),
        runner: "wine",
        playtimeMinutes: 95,
        sessions: 1,
        lastPlayedDaysAgo: 200,
      },
    ],
  },
  {
    title: "Afterglow Arcade",
    vndbId: "v90007",
    developer: "Pixel Lantern",
    releaseDate: "2020-08-21",
    lengthMinutes: 600,
    rating: 74,
    olang: "en",
    description: "Save the last arcade in town with a high-score rivalry, a broken claw machine and too much melon soda.",
    tags: ["Comedy", "Retro", "Mini-games"],
    labels: ["Finished"],
    installs: [
      {
        name: "Afterglow Arcade",
        exePath: exe("Afterglow Arcade", "Afterglow.exe"),
        runner: "wine",
        playtimeMinutes: 655,
        sessions: 8,
        lastPlayedDaysAgo: 75,
      },
    ],
  },
  {
    title: "Snowbound Express",
    originalTitle: "雪原特急",
    vndbId: "v90008",
    developer: "Studio Kumorin",
    releaseDate: "2015-12-18",
    lengthMinutes: 1800,
    rating: 77,
    olang: "ja",
    description:
      "A night train stalls in a blizzard between two stations that aren't on any map. Seven passengers, seven secrets, one conductor who won't stop smiling.",
    tags: ["Mystery", "Winter", "Closed Circle"],
    labels: ["Backlog"],
    installs: [
      {
        name: "雪原特急",
        exePath: exe("雪原特急", "setsugen.exe"),
        runner: "wine",
        japaneseLocale: true,
        playtimeMinutes: 95,
        sessions: 2,
        lastPlayedDaysAgo: 210,
      },
    ],
  },
  {
    title: "Velvet Midnight",
    vndbId: "v90009",
    developer: "Crimson Ink",
    releaseDate: "2022-03-03",
    lengthMinutes: 2100,
    rating: 70,
    olang: "en",
    description: "A jazz club, a missing singer, and a detective who is far too fond of the piano player.",
    tags: ["Romance", "Noir"],
    labels: [],
    installs: [
      {
        name: "Velvet Midnight",
        exePath: exe("Velvet Midnight", "VelvetMidnight.exe"),
        runner: "umu",
        playtimeMinutes: 260,
        sessions: 4,
        lastPlayedDaysAgo: 18,
      },
    ],
  },
  {
    title: "Paper Planets",
    vndbId: "v90010",
    developer: "Nullpoint",
    releaseDate: "2025-01-24",
    lengthMinutes: 300,
    rating: 83,
    olang: "en",
    description: "Two kids build a cardboard spaceship. One of them is convinced it actually works.",
    tags: ["Sci-fi", "Short", "Kinetic Novel"],
    labels: ["Finished"],
    installs: [
      {
        name: "Linux build",
        exePath: exe("Paper Planets", "start.sh"),
        runner: "native",
        playtimeMinutes: 288,
        sessions: 2,
        lastPlayedDaysAgo: 5,
      },
    ],
  },
  {
    title: "Shrine Maiden Overtime",
    originalTitle: "巫女さん残業中",
    vndbId: "v90011",
    developer: "Yuzuki Room",
    releaseDate: "2017-09-15",
    lengthMinutes: 1200,
    rating: 65,
    olang: "ja",
    description: "The local shrine is understaffed, the gods are filing complaints, and the paperwork is endless.",
    tags: ["Comedy", "Supernatural", "Workplace"],
    labels: ["Dropped"],
    installs: [
      {
        name: "巫女さん残業中",
        exePath: exe("巫女さん残業中", "miko.exe"),
        runner: "wine",
        japaneseLocale: true,
        separatePrefix: true,
        playtimeMinutes: 140,
        sessions: 3,
        lastPlayedDaysAgo: 300,
      },
    ],
  },
  {
    title: "The Cartographer's Daughter",
    vndbId: "v90012",
    developer: "Hanamichi Soft",
    releaseDate: "2020-05-29",
    lengthMinutes: 2700,
    rating: 80,
    olang: "en",
    description: "Her father's last map shows an island that sank a century ago. She charters a boat anyway.",
    tags: ["Adventure", "Drama", "Ocean"],
    labels: ["Wishlist"],
    // Not installed yet: shows the "Not installed" state.
    installs: [],
  },
];
