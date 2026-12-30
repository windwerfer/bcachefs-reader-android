# SPDX-License-Identifier: GPL-2.0-only
# Make a disk image with a partition table from bcachefs images that exist (docs/contracts/test-images.md, rule 4):
# a new sparse file, each field of the table written here by its name. It reads and writes regular files only, and
# DISK must not exist: never a device. All of them are below $ABFS, which has to be set. The kinds, each image whole in a partition:
#   gpt-one        a GPT; partition 1 is EFI's, with the boot sector of a FAT, partition 2 has IMAGE
#   mbr-one        an MBR; partition 1 has IMAGE, under the type 07, which is that of NTFS and exFAT
#   mbr-old-super  an MBR; partition 1 has IMAGE, and before it is what the image OLD has there, its superblock
#                  among it: a disk that was bcachefs as a whole and got its table later
#   gpt-two        a GPT; partition 1 has IMAGE, partition 2 has SECOND, partition 3 has IMAGE again: a copy, with
#                  the same UUID
#   gpt-five       a GPT with five partitions: IMAGE, SECOND, IMAGE, IMAGE, SECOND
# SECTOR: the bytes of the disk's logical blocks, 512 or 4096, in which the table counts.
# usage: ABFS=DIR python3 -I scripts/make-partitioned-image.py KIND SECTOR IMAGE DISK [OLD|SECOND]
import os
import stat
import struct
import sys
import uuid
import zlib

USAGE = "usage: python3 -I scripts/make-partitioned-image.py KIND SECTOR IMAGE DISK [OLD|SECOND]"
KINDS = ("gpt-one", "mbr-one", "mbr-old-super", "gpt-two", "gpt-five")
KINDS_WITH_ANOTHER = ("mbr-old-super", "gpt-two", "gpt-five")
MIB = 1 << 20

LINUX_DATA = uuid.UUID("0fc63daf-8483-4772-8e79-3d69d8477de4")
EFI_SYSTEM = uuid.UUID("c12a7328-f81f-11d2-ba4b-00a0c93ec93b")
DISK_GUID = uuid.UUID("11111111-2222-4333-8444-555555555555")

MBR_TYPE_NTFS_OR_EXFAT = 0x07
MBR_TYPE_PROTECTIVE = 0xEE
MBR_TABLE_AT = 446
MBR_MARK_AT = 510
MBR_MARK = b"\x55\xaa"

GPT_HEADER_BYTES = 92
GPT_REVISION = 0x00010000
GPT_ENTRIES = 128
GPT_ENTRY_BYTES = 128


def refuse(why):
    sys.exit("make-partitioned-image: " + why)


def below_abfs(path):
    """@path without links, if it is below $ABFS, where scripts/lib.sh puts every image."""
    if not os.environ.get("ABFS"):
        refuse("ABFS is not set; scripts/lib.sh does it")
    base = os.path.realpath(os.environ["ABFS"])
    real = os.path.realpath(path)
    if not real.startswith(base + os.sep):
        refuse("%s: not below %s" % (path, base))
    return real


def open_image(path):
    """The regular file @path, to be read."""
    # O_NONBLOCK: the open of a FIFO would wait.
    image = open(path, "rb", opener=lambda name, flags: os.open(name, flags | os.O_NONBLOCK))
    if not stat.S_ISREG(os.fstat(image.fileno()).st_mode):
        refuse("%s: not a regular file" % path)
    return image


def mbr_entry(kind, first, blocks):
    # The addresses in cylinders, heads and sectors are not used.
    return struct.pack("<B3sB3sII", 0, bytes(3), kind, bytes(3), first, blocks)


def put_mbr(disk, entry):
    disk.seek(MBR_TABLE_AT)
    disk.write(entry)
    disk.seek(MBR_MARK_AT)
    disk.write(MBR_MARK)


def gpt_entry(number, kind, first, last):
    partition_guid = uuid.UUID(int=DISK_GUID.int + number)
    attributes = 0
    name = ("test %d" % number).encode("utf-16-le").ljust(72, b"\0")
    return kind.bytes_le + partition_guid.bytes_le + struct.pack("<QQQ", first, last, attributes) + name


def gpt_header(sector, disk_sectors, place, other_place, entries_place, entries):
    table_sectors = GPT_ENTRIES * GPT_ENTRY_BYTES // sector
    first_usable = 2 + table_sectors
    last_usable = disk_sectors - table_sectors - 2

    def pack(checksum):
        return struct.pack(
            "<8sIIIIQQQQ16sQIII",
            b"EFI PART",
            GPT_REVISION,
            GPT_HEADER_BYTES,
            checksum,
            0,  # reserved
            place,
            other_place,
            first_usable,
            last_usable,
            DISK_GUID.bytes_le,
            entries_place,
            GPT_ENTRIES,
            GPT_ENTRY_BYTES,
            zlib.crc32(entries),
        )

    # The header's checksum counts as zero in itself.
    return pack(zlib.crc32(pack(0)))


def put_gpt(disk, sector, disk_bytes, partitions):
    """@partitions: the type, the start and the length in bytes of each."""
    disk_sectors = disk_bytes // sector
    put_mbr(disk, mbr_entry(MBR_TYPE_PROTECTIVE, 1, disk_sectors - 1))
    entries = b""
    for number, (kind, start, length) in enumerate(partitions, 1):
        entries += gpt_entry(number, kind, start // sector, (start + length) // sector - 1)
    entries = entries.ljust(GPT_ENTRIES * GPT_ENTRY_BYTES, b"\0")
    first, last = 1, disk_sectors - 1
    last_entries = last - len(entries) // sector
    for place, other_place, entries_place in [(first, last, 2), (last, first, last_entries)]:
        disk.seek(place * sector)
        disk.write(gpt_header(sector, disk_sectors, place, other_place, entries_place, entries))
        disk.seek(entries_place * sector)
        disk.write(entries)


def fat_boot_sector(sector, length):
    fields = struct.pack(
        "<3s8sHBHBHHBHHHII",
        b"\xeb\x3c\x90",  # a jump over the fields
        b"mkfs.fat",
        sector,  # bytes per sector
        1,  # sectors per cluster
        1,  # reserved sectors
        2,  # tables
        512,  # entries of the root directory
        length // sector if length // sector < 1 << 16 else 0,
        0xF8,  # the medium: a hard disk
        1,  # sectors per table
        32,  # sectors per track
        2,  # heads
        0,  # sectors before the partition
        0,  # sectors, if more than 16 bits
    )
    names = struct.pack("<BBBI11s8s", 0x80, 0, 0x29, 0x12345678, b"EFI        ", b"FAT12   ")
    return (fields + names).ljust(MBR_MARK_AT, b"\0") + MBR_MARK


def copy(image, disk, at, length):
    """@length bytes from the start of @image to @at in @disk; what is zero stays a hole."""
    image.seek(0)
    for offset in range(0, length, MIB):
        piece = image.read(min(MIB, length - offset))
        if piece.count(0) != len(piece):
            disk.seek(at + offset)
            disk.write(piece)


def whole_blocks(image):
    """The length of @image."""
    length = os.fstat(image.fileno()).st_size
    if length == 0 or length % 4096:
        refuse("%s: %d bytes, not whole blocks of 4096" % (image.name, length))
    return length


def main():
    arguments = sys.argv[1:]
    if len(arguments) not in (4, 5):
        sys.exit(USAGE)
    kind, sector, image_path, disk_path = arguments[:4]
    if kind not in KINDS or sector not in ("512", "4096"):
        sys.exit(USAGE)
    if (kind in KINDS_WITH_ANOTHER) != (len(arguments) == 5):
        sys.exit("make-partitioned-image: mbr-old-super takes OLD, gpt-two and gpt-five SECOND, the others nothing; " + USAGE)
    sector = int(sector)
    image = open_image(below_abfs(image_path))
    another = open_image(below_abfs(arguments[4])) if len(arguments) == 5 else None
    length = whole_blocks(image)
    images = [(image, length)]
    if kind in ("gpt-two", "gpt-five"):
        second = (another, whole_blocks(another))
        images += [second, (image, length)]
    if kind == "gpt-five":
        images += [(image, length), second]
    disk_path = below_abfs(disk_path)
    # "x": a new file, so never a device or anything else that is there.
    with open(disk_path, "xb") as disk:
        start = 2 * MIB if kind == "gpt-one" else MIB
        disk_bytes = start + sum(length for _, length in images) + MIB
        disk.truncate(disk_bytes)
        if kind == "mbr-old-super":
            copy(another, disk, 0, MIB)
        partitions = []
        at = start
        for one, bytes_of_it in images:
            copy(one, disk, at, bytes_of_it)
            partitions.append((LINUX_DATA, at, bytes_of_it))
            at += bytes_of_it
        if kind == "gpt-one":
            disk.seek(MIB)
            disk.write(fat_boot_sector(sector, MIB))
            partitions.insert(0, (EFI_SYSTEM, MIB, MIB))
        if kind.startswith("gpt-"):
            put_gpt(disk, sector, disk_bytes, partitions)
        else:
            put_mbr(disk, mbr_entry(MBR_TYPE_NTFS_OR_EXFAT, start // sector, length // sector))
    print("make-partitioned-image: %s (%s, blocks of %d): partition from %d on" % (disk_path, kind, sector, start))


main()
