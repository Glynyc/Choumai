import assert from "node:assert/strict";
import { test } from "node:test";
import { checkRequirements, requiredVersions } from "./glibc-check.mjs";

// Shaped like `readelf -V -W` output (addresses and counts shortened).
const BINARY = `
Version symbols section '.gnu.version' contains 3 entries:
 Addr: 0x0000000000001234  Offset: 0x001234  Link: 6 (.dynsym)
  000:   0 (*local*)       2 (GLIBC_2.34)    3 (GLIBC_2.43)

Version needs section '.gnu.version_r' contains 2 entries:
 Addr: 0x0000000000002000  Offset: 0x002000  Link: 7 (.dynstr)
  000000: Version: 1  File: libgcc_s.so.1  Cnt: 1
  0x0010:   Name: GCC_3.0  Flags: none  Version: 5
  0x0020: Version: 1  File: libc.so.6  Cnt: 3
  0x0030:   Name: GLIBC_2.34  Flags: none  Version: 2
  0x0040:   Name: GLIBC_2.43  Flags: none  Version: 3
  0x0050:   Name: GLIBC_ABI_GNU2_TLS  Flags: none  Version: 4
`;

const LIBRARY = `
Version definition section '.gnu.version_d' contains 2 entries:
 Addr: 0x0000000000000300  Offset: 0x000300  Link: 5 (.dynstr)
  000000: Rev: 1  Flags: BASE  Index: 1  Cnt: 1  Name: libfoo.so.1
  0x001c: Rev: 1  Flags: none  Index: 2  Cnt: 1  Name: GLIBC_2.99

Version needs section '.gnu.version_r' contains 1 entry:
 Addr: 0x0000000000000400  Offset: 0x000400  Link: 5 (.dynstr)
  000000: Version: 1  File: libc.so.6  Cnt: 2
  0x0010:   Name: GLIBC_2.2.5  Flags: none  Version: 3
  0x0020:   Name: GLIBC_2.17  Flags: none  Version: 4
`;

test("only the version needs section counts", () => {
  assert.deepEqual(requiredVersions(BINARY), ["GCC_3.0", "GLIBC_2.34", "GLIBC_2.43", "GLIBC_ABI_GNU2_TLS"]);
  // GLIBC_2.99 is defined by the library, not needed by it.
  assert.deepEqual(requiredVersions(LIBRARY), ["GLIBC_2.2.5", "GLIBC_2.17"]);
  assert.deepEqual(requiredVersions("no version info"), []);
});

test("a build on a newer glibc fails, naming each problem", () => {
  const r = checkRequirements({ "usr/bin/choumai": requiredVersions(BINARY), "usr/lib/libfoo.so.1": requiredVersions(LIBRARY) });
  assert.equal(r.highest, "2.43");
  assert.deepEqual(r.problems, [
    { file: "usr/bin/choumai", version: "GLIBC_2.43" },
    { file: "usr/bin/choumai", version: "GLIBC_ABI_GNU2_TLS" },
  ]);
});

test("an Ubuntu 22.04 build passes", () => {
  const r = checkRequirements({ a: ["GLIBC_2.35", "GLIBC_2.2.5", "GCC_4.2.0", "GLIBCXX_3.4.30"], b: ["GLIBC_2.17"] });
  assert.equal(r.highest, "2.35");
  assert.deepEqual(r.problems, []);
});

test("versions compare numerically, not as text", () => {
  assert.deepEqual(checkRequirements({ a: ["GLIBC_2.4"] }).problems, []);
  assert.deepEqual(checkRequirements({ a: ["GLIBC_2.100"] }).problems, [{ file: "a", version: "GLIBC_2.100" }]);
  assert.equal(checkRequirements({ a: ["GLIBC_2.9", "GLIBC_2.10"] }).highest, "2.10");
  assert.equal(checkRequirements({}).highest, null);
});
