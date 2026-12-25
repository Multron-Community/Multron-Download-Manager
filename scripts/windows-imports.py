import struct
import sys

RUNTIME = ("vcruntime", "msvcp", "concrt", "vcomp", "ucrtbased")


def text(data, at):
    return data[at:data.index(b"\0", at)].decode("ascii", "replace")


def read(path):
    data = open(path, "rb").read()
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    if data[pe:pe + 4] != b"PE\0\0":
        raise ValueError("not a Windows program")
    count = struct.unpack_from("<H", data, pe + 6)[0]
    optional = pe + 24
    wide = struct.unpack_from("<H", data, optional)[0] == 0x20B
    table = optional + struct.unpack_from("<H", data, pe + 20)[0]
    folders = optional + (112 if wide else 96)
    sections = [struct.unpack_from("<IIII", data, table + 40 * i + 8) for i in range(count)]

    def at(rva):
        for size, start, raw, offset in sections:
            if start <= rva < start + max(size, raw):
                return rva - start + offset
        raise ValueError(f"address {rva:#x} is in no section")

    names = []
    for folder, step, field in ((1, 20, 12), (13, 32, 4)):
        rva = struct.unpack_from("<I", data, folders + 8 * folder)[0]
        while rva:
            name = struct.unpack_from("<I", data, at(rva) + field)[0]
            if not name:
                break
            names.append(text(data, at(name)))
            rva += step
    config = struct.unpack_from("<I", data, folders + 8 * 10)[0]
    flags = struct.unpack_from("<H", data, at(config) + (78 if wide else 54))[0] if config else 0
    return names, flags


def main():
    bad = False
    for path in sys.argv[1:]:
        names, flags = read(path)
        extra = sorted({n for n in names if n.lower().startswith(RUNTIME)})
        if extra:
            print(f"::error::{path} needs {', '.join(extra)}, which a fresh Windows does not have")
            bad = True
        if flags != 0x800:
            print(f"::error::{path} looks for its libraries beside the program (load flags {flags:#x}, expected 0x800)")
            bad = True
        if not extra and flags == 0x800:
            print(f"{path}: {len(names)} libraries, all part of Windows and only loaded from System32")
    sys.exit(1 if bad or len(sys.argv) < 2 else 0)


main()
