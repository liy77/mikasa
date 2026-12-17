// Linux x64: node scripts/bench_astra_csv.mjs /path/to/release/astra [ROWS]
import { strict as assert } from "node:assert";
import { spawnSync } from "node:child_process";
import { closeSync, copyFileSync, mkdtempSync, openSync, readSync, rmSync, statSync, writeFileSync } from "node:fs";
import { cpus, tmpdir } from "node:os";
import { join, resolve } from "node:path";

const [compiler, rowArgument = "400000"] = process.argv.slice(2);
assert(compiler && process.platform === "linux" && process.arch === "x64", "provide an Astra binary on Linux x64");
const rows = Number(rowArgument);
assert(Number.isInteger(rows) && rows >= 1 && rows <= 2_000_000, "ROWS must be 1..2000000");
const dir = mkdtempSync(join(tmpdir(), "astra-csv-bench-"));
const astra = resolve(compiler);
const env = { ...process.env, PATH: join(dir, "no-tools"), LC_ALL: "C" };
const quoted = (text) => '"' + text.replaceAll('"', '""') + '"';
const minimallyQuoted = (text) => /[,"\r\n]/.test(text) ? quoted(text) : text;

function invoke(exe, args, output = "ignore") {
    const r = spawnSync(exe, args, { cwd: dir, env, stdio: ["ignore", output, "pipe"] });
    assert.ifError(r.error);
    assert.equal(r.status, 0, String(r.stderr));
}

function sameBytes(a, b) {
    const size = statSync(a).size;
    assert.equal(size, statSync(b).size);
    const aa = openSync(a, "r"), bb = openSync(b, "r");
    try {
        const left = Buffer.alloc(64 * 1024), right = Buffer.alloc(left.length);
        let offset = 0;
        while (offset < size) {
            const length = Math.min(left.length, size - offset);
            assert.equal(readSync(aa, left, 0, length, offset), length);
            assert.equal(readSync(bb, right, 0, length, offset), length);
            assert(left.subarray(0, length).equals(right.subarray(0, length)), `output differs near byte ${offset}`);
            offset += length;
        }
    } finally {
        closeSync(aa);
        closeSync(bb);
    }
}

function fixtures(input, expected) {
    const ii = openSync(input, "w"), ee = openSync(expected, "w");
    try {
        const messages = ["normal", 'quoted "name"', "São Paulo, BR", "line\r\nother\nline", "", "  keep spaces  "];
        let a = "", b = "";
        for (let i = 0; i < rows; i++) {
            const fields = [`row-${i}`, messages[i % messages.length], (i * 7_919 % 100_000).toString(), "native CSV"];
            a += fields.map(i % 3 === 0 ? quoted : minimallyQuoted).join(",") + (i % 2 === 0 ? "\r\n" : "\n");
            b += fields.map(quoted).join(",") + "\r\n";
            if (i % 2_048 === 2_047 || i + 1 === rows) {
                writeFileSync(ii, a);
                writeFileSync(ee, b);
                a = "";
                b = "";
            }
        }
    } finally {
        closeSync(ii);
        closeSync(ee);
    }
}

try {
    const input = join(dir, "mixed.csv"), expected = join(dir, "expected.csv");
    const actual = join(dir, "actual.csv"), exe = join(dir, "mika-csv");
    fixtures(input, expected);
    copyFileSync(new URL("../examples/native/csv_filter.mika", import.meta.url), join(dir, "main.mika"));
    invoke(astra, ["lock", "--target", "linux-x86_64"]);
    invoke(astra, ["native", "--locked", "--target", "linux-x86_64", "-o", exe]);

    const verify = () => {
        const fd = openSync(actual, "w");
        try {
            invoke(exe, [input], fd);
        } finally {
            closeSync(fd);
        }
        sameBytes(actual, expected);
    };
    verify();
    const sink = openSync("/dev/null", "w");
    let samples;
    try {
        for (let i = 0; i < 3; i++) invoke(exe, [input], sink);
        samples = Array.from({ length: 12 }, () => {
            const start = process.hrtime.bigint();
            invoke(exe, [input], sink);
            return Number(process.hrtime.bigint() - start) / 1e6;
        });
    } finally {
        closeSync(sink);
    }
    verify();
    const bytes = statSync(input).size;
    const sorted = [...samples].sort((a, b) => a - b);
    const median = (sorted[5] + sorted[6]) / 2;
    console.log(JSON.stringify({
        cpu: cpus()[0]?.model, rows, bytes, binary_bytes: statSync(exe).size,
        median_ms: median, p90_ms: sorted[10], mib_per_second: bytes / 2 ** 20 / (median / 1e3),
        raw_ms: samples,
    }));
} finally {
    rmSync(dir, { recursive: true, force: true });
}
