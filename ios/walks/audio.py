"""Tiny valid FLAC and MP3 files with real tags, written from scratch: no encoder, no music.

A silent FLAC frame is a dozen bytes whatever it spans, so a three-minute track is a few kilobytes and
18,000 of them fit on a runner. An MP3's Xing header says how long and how big the whole file would be,
which is what players and delune read its length and bitrate from.
"""

import hashlib
import random
import struct
import zlib

BLOCK = 16384


def _crc_table(poly, bits):
    top = 1 << (bits - 1)
    mask = (1 << bits) - 1
    table = []
    for n in range(256):
        c = n << (bits - 8)
        for _ in range(8):
            c = ((c << 1) ^ poly if c & top else c << 1) & mask
        table.append(c)
    return table


_CRC8 = _crc_table(0x07, 8)
_CRC16 = _crc_table(0x8005, 16)


def _crc8(data):
    c = 0
    for b in data:
        c = _CRC8[c ^ b]
    return c


def _crc16(data):
    c = 0
    table = _CRC16
    for b in data:
        c = ((c << 8) & 0xFFFF) ^ table[(c >> 8) ^ b]
    return c


def _utf8(n):
    """FLAC numbers frames the way UTF-8 writes characters."""
    return chr(n).encode() if n < 0xD800 else chr(n + 0x800).encode()


_RATES = {44100: 0b1001, 48000: 0b1010, 96000: 0b1011}
_BITS = {16: 0b100, 24: 0b110}


def _frame(number, samples, rate, bits, body):
    channels = 1 if len(body) == 2 else 0
    head = bytes([0xFF, 0xF8, 0b0111 << 4 | _RATES[rate], channels << 4 | _BITS[bits] << 1])
    head += _utf8(number) + struct.pack(">H", samples - 1)
    head += bytes([_crc8(head)])
    frame = head + b"".join(body)
    return frame + struct.pack(">H", _crc16(frame))


class _Silence:
    """Every silent track of one format starts with the same frames, so they're made once."""

    def __init__(self, rate, bits):
        self.rate, self.bits = rate, bits
        self.data = bytearray()
        self.ends = [0]
        self.body = [b"\x00" + bytes(bits // 8)] * 2

    def take(self, frames):
        while len(self.ends) <= frames:
            self.data += _frame(len(self.ends) - 1, BLOCK, self.rate, self.bits, self.body)
            self.ends.append(len(self.data))
        return bytes(self.data[: self.ends[frames]])


_silences = {}


def _block(kind, data, last=False):
    return bytes([kind | (0x80 if last else 0)]) + len(data).to_bytes(3, "big") + data


def _comments(tags):
    out = struct.pack("<I", 6) + b"delune"
    lines = [f"{key}={value}".encode() for key, value in tags if value is not None]
    out += struct.pack("<I", len(lines))
    for line in lines:
        out += struct.pack("<I", len(line)) + line
    return out


def _flac(rate, bits, channels, total, md5, tags, frames):
    info = struct.pack(">HH", BLOCK, BLOCK) + bytes(6)
    info += (rate << 44 | (channels - 1) << 41 | (bits - 1) << 36 | total).to_bytes(8, "big") + md5
    return b"fLaC" + _block(0, info) + _block(4, _comments(tags)) + _block(1, bytes(1024), last=True) + frames


def silent_flac(seconds, tags, rate=44100, bits=16):
    """Silence of about `seconds` (whole blocks), stereo."""
    frames = max(1, round(seconds * rate / BLOCK))
    silence = _silences.setdefault((rate, bits), _Silence(rate, bits))
    return _flac(rate, bits, 2, frames * BLOCK, bytes(16), tags, silence.take(frames))


def noise_flac(seconds, tags, seed):
    """Quiet noise, mono 16/44.1: something for the import checks to listen to."""
    rng = random.Random(seed)
    frames = max(1, round(seconds * 44100 / BLOCK))
    out, md5 = [], hashlib.md5()
    for number in range(frames):
        # Bytes of noise with the high byte kept small, so it isn't at full volume.
        raw = bytearray(rng.randbytes(BLOCK * 2))
        raw[0::2] = raw[0::2].translate(_QUIET)
        out.append(_frame(number, BLOCK, 44100, 16, [b"\x02" + bytes(raw)]))
        little = bytearray(len(raw))
        little[0::2], little[1::2] = raw[1::2], raw[0::2]
        md5.update(little)
    return _flac(44100, 16, 1, frames * BLOCK, md5.digest(), tags, b"".join(out))


_QUIET = bytes((b % 32 - 16) & 0xFF for b in range(256))

_MP3_INDEX = {128: 9, 192: 11, 256: 13, 320: 14}


def _synchsafe(n):
    return bytes([n >> 21 & 0x7F, n >> 14 & 0x7F, n >> 7 & 0x7F, n & 0x7F])


_ID3 = {
    "TITLE": "TIT2", "ARTIST": "TPE1", "ALBUMARTIST": "TPE2", "ALBUM": "TALB", "DATE": "TDRC",
    "TRACKNUMBER": "TRCK", "DISCNUMBER": "TPOS", "GENRE": "TCON",
}


def silent_mp3(seconds, tags, kbps=320):
    """The first moments of a silent MP3 whose Xing header says it's `seconds` long at `kbps`."""
    frames = max(1, round(seconds * 44100 / 1152))
    size = 144_000 * kbps // 44100
    head = bytes([0xFF, 0xFB, _MP3_INDEX[kbps] << 4, 0x04])
    silent = head + bytes(size - 4)
    xing = b"Info" + struct.pack(">III", 3, frames, (frames + 1) * size)
    first = head + bytes(32) + xing
    first += bytes(size - len(first))
    body = b""
    for key, value in tags:
        if value is None:
            continue
        if key in _ID3:
            name, text = _ID3[key], b"\x03" + str(value).encode()
        else:
            name, text = "TXXX", b"\x03" + key.encode() + b"\x00" + str(value).encode()
        body += name.encode() + _synchsafe(len(text)) + b"\x00\x00" + text
    return b"ID3\x04\x00\x00" + _synchsafe(len(body)) + body + first + silent * 8


def png(size, colour):
    """A square in one colour with a lighter corner, so covers can be told apart."""
    r, g, b = colour
    plain, light = bytes((r, g, b)), bytes(min(255, c + 60) for c in (r, g, b))
    half = size // 2
    rows = (b"\x00" + light * half + plain * (size - half)) * half + (b"\x00" + plain * size) * (size - half)

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    header = struct.pack(">IIBBBBB", size, size, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")
