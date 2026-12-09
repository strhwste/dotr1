#!/usr/bin/env python3
"""Packs a staging directory into a cpio newc (ASCII, 070701) initramfs.

The kernel's initramfs unpacker wants a flat cpio archive; this writes one
without depending on any host tool beyond Python. Executable bits are set for
the entries this harness runs; everything else is 0644.

    python3 mkcpio.py STAGE-DIR OUT.cpio
"""
import os
import stat
import sys

# Archive names that get the executable bit.
EXECUTABLE = {"init", "bin/busybox", "usr/bin/nemo-speech"}


def cpio_newc(entries):
    out = bytearray()

    def header(name, mode, filesize, mtime=0):
        fields = [
            0x1FF4A2F2,  # ino (fixed)
            mode,
            0,  # uid
            0,  # gid
            1,  # nlink
            mtime,
            filesize,
            0,  # devmajor
            0,  # devminor
            0,  # rdevmajor
            0,  # rdevminor
            len(name) + 1,  # namesize (incl NUL)
            0,  # check
        ]
        out.extend(b"070701" + b"".join(b"%08X" % f for f in fields))
        out.extend(name.encode() + b"\x00")
        while len(out) % 4:
            out.extend(b"\x00")

    def pad(data):
        out.extend(data)
        while len(out) % 4:
            out.extend(b"\x00")

    for full, arcname in entries:
        st = os.stat(full)
        mtime = int(st.st_mtime)
        if stat.S_ISDIR(st.st_mode):
            header(arcname, 0o040755, 0, mtime)
        elif stat.S_ISREG(st.st_mode):
            mode = 0o100755 if arcname in EXECUTABLE else 0o100644
            header(arcname, mode, st.st_size, mtime)
            with open(full, "rb") as f:
                pad(f.read())
        else:
            raise SystemExit(f"unsupported file type: {full}")

    header("TRAILER!!!", 0, 0)
    return bytes(out)


root = os.path.abspath(sys.argv[1])
dest = sys.argv[2]
entries = []
for dirpath, dirnames, filenames in os.walk(root):
    dirnames.sort()
    filenames.sort()
    rel = os.path.relpath(dirpath, root)
    if rel != ".":
        entries.append((dirpath, rel.replace("\\", "/")))
    for fn in filenames:
        p = os.path.join(dirpath, fn)
        arc = os.path.relpath(p, root).replace("\\", "/")
        entries.append((p, arc))

data = cpio_newc(entries)
with open(dest, "wb") as f:
    f.write(data)
print(f"wrote {dest}: {len(data)} bytes, {len(entries)} entries")