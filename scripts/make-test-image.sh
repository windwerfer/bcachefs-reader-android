#!/bin/bash
# SPDX-License-Identifier: GPL-2.0-only
# Make a test image: a fixed tree, put into a bcachefs image file by the engine's own
# `bcachefs format --source` (no mount, no loop device, no root), its manifest
# (scripts/tree-manifest.py) and its sha256, as OUTDIR/KIND.img, KIND.manifest, KIND.img.sha256.
# Rebuilds from scratch on every run. Rules: docs/contracts/test-images.md. The kinds:
#   smoke       the smoke tree, default options
#   compressed  the smoke tree, compressible files and one called as a rescued file is, zstd compression
#   nochecksum  the tree of compressed, zstd compression and no checksums of file data
#   encrypted   the smoke tree, encrypted (chacha20/poly1305) under the passphrase in
#               OUTDIR/passphrase, a fixed test passphrase that protects nothing; and
#               OUTDIR/clear-key.img, the same filesystem before the passphrase was set: encrypted,
#               its key stored in the clear (opens without a passphrase)
#   many        the smoke tree and 10 000 small files in one directory, among them 16 symlinks to
#               folders; and one of the files under a second name in another directory
#   unclean     the many tree, the format killed partway through copying it: a filesystem in use,
#               not shut down, its journal to be replayed. It holds a part of the tree, another one
#               on each run, so it has no manifest
#   long-journal  the smoke tree on 9 GiB, a sparse file of some MiB: a journal of 72 MiB, more than the app
#               has the engine read whole. No sha256, which would read all of it
#   links       the smoke tree and links/: symlinks to directories (direct, chained, to its own
#               directory and the root) and symlinks to leave out (broken, escaping, absolute, loops)
#   snapshots   the smoke tree, put in as the others; then filled by tools/host-smoke's
#               abfs-make-snapshots, on the image file only: a subvolume work/, whose files share data with
#               random-1m.bin; 1100 snapshots of it in snapshots/, the second half after a file of it was
#               changed, one removed and one made; and 1100 empty subvolumes in subvolumes/
#   usb-stick   the smoke tree and a large file: OUTDIR/tree and usb-stick.manifest are what the
#               owner puts on the test stick (docs/usb-stick.md); this script writes only files
# usage: scripts/make-test-image.sh [--kind KIND] [--uuid UUID] [OUTDIR]
#        (KIND defaults to smoke, UUID to one for all images, OUTDIR to $ABFS/images/KIND; ABFS defaults to
#        /var/tmp/abfs)
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
# shellcheck source=scripts/lib.sh
. "$ROOT/scripts/lib.sh"
USAGE="usage: scripts/make-test-image.sh [--kind KIND] [--uuid UUID] [OUTDIR]"
KIND=smoke
UUID=8a3c1e52-6b0d-4c3f-9f1e-0123456789ab
while [[ "${1-}" = --* ]]; do
  [[ $# -ge 2 ]] || { echo "$USAGE" >&2; exit 2; }
  case $1 in
    --kind) KIND=$2 ;;
    --uuid) UUID=$2 ;;
    *) echo "$USAGE" >&2; exit 2 ;;
  esac
  shift 2
done
[[ $# -le 1 ]] || { echo "$USAGE" >&2; exit 2; }
OUT=${1:-$ABFS/images/$KIND}
IMAGE_MIB=64
LABEL=abfs-$KIND
# What each kind adds to the smoke tree (the Python below), and its format options.
case "$KIND" in
  smoke) FORMAT_OPTS=() ;;
  compressed) FORMAT_OPTS=(--compression=zstd) ;;
  nochecksum) FORMAT_OPTS=(--compression=zstd --data_checksum=none) ;;
  # Three steps, in this order (docs/pitfalls.md): the key is stored unwrapped, the tree copied,
  # then the passphrase set.
  encrypted) FORMAT_OPTS=(--encrypted --no_passphrase) ;;
  many | unclean) FORMAT_OPTS=() ;;
  links | snapshots) FORMAT_OPTS=() ;;
  long-journal) FORMAT_OPTS=(); IMAGE_MIB=9216 ;;
  usb-stick) FORMAT_OPTS=(); IMAGE_MIB=256 ;;
  *) echo "make-test-image: unknown kind $KIND; $USAGE" >&2; exit 2 ;;
esac

OUT=$(scratch_dir OUTDIR "$OUT")

"$ROOT/scripts/apply-patches.sh"
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$ABFS/target}
(cd "$ROOT/bcachefs-tools" && cargo build --locked --release --quiet --bin bcachefs)
BCACHEFS=$CARGO_TARGET_DIR/release/bcachefs
if [[ "$KIND" = snapshots ]]; then
  # More in one folder than one call of the engine's readdir listed (tools/fs-read, READDIR_PIECE).
  SNAPSHOTS=1100
  (cd "$ROOT/tools" && RUSTC_BOOTSTRAP=$ENGINE_RUSTC_BOOTSTRAP \
    cargo build --locked --release --quiet -p abfs-host-smoke --bin abfs-make-snapshots)
fi

rm -rf "$OUT"
mkdir -p "$OUT/tree"
TREE=$OUT/tree

# The tree. Pseudo-random data is SHAKE-256 of a fixed seed: the same bytes on every host.
python3 -I - "$TREE" "$KIND" <<'EOF'
import hashlib, os, sys
tree, kind = sys.argv[1], sys.argv[2]
def put(path, data):
    full = os.path.join(tree, path)
    os.makedirs(os.path.dirname(full), exist_ok=True)
    with open(full, "wb") as f:
        f.write(data)
def noise(seed, n):
    return hashlib.shake_256(b"androidbcachefs smoke " + seed.encode()).digest(n)
put("hello.txt", b"Hello from androidbcachefs.\n")
put("empty", b"")
put("random-1m.bin", noise("random-1m", 1 << 20))
put("large-5m.bin", noise("large-5m", (5 << 20) + 123))
put("nested/top.txt", b"one level down\n")
put("nested/level1/mid.txt", b"two levels down\n")
put("nested/level1/level2/deep.txt", b"three levels down\n")
put("nested/level1/level2/odd-4097.bin", noise("odd-4097", 4097))
put("grüße-日本.txt", "Grüße, 日本\n".encode())
os.symlink("hello.txt", os.path.join(tree, "link-to-hello"))
# Every bcachefs has an empty lost+found from format; copying skips the source's.
os.mkdir(os.path.join(tree, "lost+found"))
if kind in ("compressed", "nochecksum"):
    # Text that compresses well, over several of the engine's extents; and a file that does not.
    lines = b"".join(b"line %06d: the same words again and again\n" % i for i in range(100000))
    put("compressible/text-4m.txt", lines)
    put("compressible/zeroes-3m.bin", bytes(3 << 20))
    put("compressible/mixed.bin", noise("mixed", 300000) + lines[:700000])
if kind == "compressed":
    # Called as the rescue place would call random-1m.bin.
    put("random-1m.bin.incomplete", b"a file of its own\n")
if kind in ("many", "unclean"):
    # One directory over many btree nodes of dirents; each file holds its own name.
    for i in range(10000):
        put("many/file-%05d" % i, b"file %d\n" % i)
if kind == "many":
    # Symlinks to two folders, their names spread over those nodes.
    for i in range(16):
        os.symlink("../nested/level1" if i % 2 else "../nested", os.path.join(tree, "many", "to-folder-%02d" % i))
    # A file with two names, in two folders.
    os.link(os.path.join(tree, "many", "file-00000"), os.path.join(tree, "nested", "file-00000"))
if kind == "links":
    # What the provider shows of each (documents-provider.md, *Documents*): the first four as the
    # directory they resolve to, under their own names; the rest left out.
    os.mkdir(os.path.join(tree, "links"))
    for name, target in [
        ("dir", "../nested"),
        ("chain", "dir/level1"),
        ("chain2", "chain"),
        ("up", ".."),
        ("broken", "missing/"),
        ("escape", "../.."),
        ("absolute", "/etc"),
        ("loop-a", "loop-b/"),
        ("loop-b", "loop-a/"),
    ]:
        os.symlink(target, os.path.join(tree, "links", name))
if kind == "snapshots":
    os.mkdir(os.path.join(tree, "snapshots"))
    os.mkdir(os.path.join(tree, "subvolumes"))
if kind == "usb-stick":
    # Many full-size USB reads in a row, over many of the engine's extents; an odd length.
    put("large-128m.bin", noise("large-128m", (128 << 20) + 4097))
EOF

IMG=$OUT/$KIND.img
if [[ "$KIND" = unclean ]]; then
  # Killed once the entry of this file, of the 10 000, is somewhere in the image; again if the
  # format ended first. A name in the image is on its way through the journal: no timing to guess.
  # Late, so that the journal has had several flushes: an early kill can leave the first one alone,
  # without which there is no filesystem yet (tools/app/rust/tests/damage.rs takes the newest away).
  REACHED="file-09000"
  TRIES=5
  for ((try = 1; ; try++)); do
    rm -f "$IMG"
    truncate -s "${IMAGE_MIB}M" "$IMG"
    "$BCACHEFS" format --quiet --uuid="$UUID" --fs_label="$LABEL" --source="$TREE" "$IMG" &
    writer=$!
    while kill -0 "$writer" 2>/dev/null && ! grep -qaF "$REACHED" "$IMG"; do sleep 0.02; done
    # It may have ended since: then its status is not that of a kill, and the image is clean.
    kill -KILL "$writer" 2>/dev/null || true
    status=0
    wait "$writer" 2>/dev/null || status=$?
    [[ "$status" -ne 137 ]] || break
    [[ "$status" -eq 0 ]] || { echo "make-test-image: format: exit $status" >&2; exit 1; }
    [[ "$try" -lt "$TRIES" ]] || { echo "make-test-image: $TRIES formats ended before the kill" >&2; exit 1; }
  done
  sha256sum "$IMG" | cut -d' ' -f1 > "$IMG.sha256"
  echo "make-test-image: $IMG ($IMAGE_MIB MiB, $KIND), killed at try $try"
  exit 0
fi
truncate -s "${IMAGE_MIB}M" "$IMG"
"$BCACHEFS" format --quiet --uuid="$UUID" --fs_label="$LABEL" "${FORMAT_OPTS[@]}" --source="$TREE" "$IMG"
if [[ "$KIND" = encrypted ]]; then
  cp "$IMG" "$OUT/clear-key.img"
  echo "androidbcachefs test passphrase" > "$OUT/passphrase"
  # set-passphrase reads the new passphrase twice from stdin.
  cat "$OUT/passphrase" "$OUT/passphrase" | "$BCACHEFS" set-passphrase "$IMG" > /dev/null
fi
if [[ "$KIND" = snapshots ]]; then
  "$CARGO_TARGET_DIR/release/abfs-make-snapshots" "$IMG" "$SNAPSHOTS"
  # The same in the tree, as abfs-make-snapshots has it: blocks of random-1m.bin.
  python3 -I - "$TREE" "$SNAPSHOTS" <<'EOF'
import os, sys
tree, count = sys.argv[1], int(sys.argv[2])
with open(os.path.join(tree, "random-1m.bin"), "rb") as f:
    data = f.read()
def put(folder, files):
    os.mkdir(os.path.join(tree, folder))
    for name, blocks in files.items():
        with open(os.path.join(tree, folder, name), "wb") as f:
            f.write(b"".join(data[at * 4096:(at + 1) * 4096] for at in blocks))
before = {"same.bin": (0, 1), "changed.bin": (2, 3), "gone.bin": (4, 5)}
after = {"same.bin": (0, 1), "changed.bin": (2, 6), "new.bin": (7, 8)}
put("work", after)
for nr in range(count):
    put("snapshots/%04d" % nr, before if nr < count // 2 else after)
    put("subvolumes/%04d" % nr, {})
EOF
fi

python3 -I "$ROOT/scripts/tree-manifest.py" "$TREE" > "$OUT/$KIND.manifest"
[[ "$KIND" = long-journal ]] || sha256sum "$IMG" | cut -d' ' -f1 > "$IMG.sha256"
echo "make-test-image: $IMG ($IMAGE_MIB MiB, $KIND), $(wc -l < "$OUT/$KIND.manifest") manifest entries"
