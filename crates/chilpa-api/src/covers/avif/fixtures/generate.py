"""Writes the AVIF pictures `covers::avif`'s tests decode.

Made offline with Pillow's own AVIF encoder (Pillow 13.0.0, libavif 1.3.0):

    python3 generate.py <folder>

Each is a still picture of one item, as a server's cover is. libavif writes
the colors in the `colr` box (BT.601 matrix) and leaves them unspecified in
the AV1 sequence header, so the tests also check the box is read.
"""
import sys
from pathlib import Path

from PIL import Image

QUADRANTS = [(255, 0, 0), (0, 255, 0), (0, 0, 255), (255, 255, 255)]


def quadrants(width, height):
    """Red, green, blue and white quarters, left to right, top to bottom."""
    picture = Image.new("RGB", (width, height))
    for y in range(height):
        for x in range(width):
            below = 2 if y >= height // 2 else 0
            right = 1 if x >= width // 2 else 0
            picture.putpixel((x, y), QUADRANTS[below + right])
    return picture


def main(folder):
    folder = Path(folder)
    folder.mkdir(parents=True, exist_ok=True)
    quadrants(16, 16).save(folder / "quadrants-420-limited.avif", quality=95, subsampling="4:2:0", range="limited")
    quadrants(17, 11).save(folder / "quadrants-444-full.avif", quality=95, subsampling="4:4:4", range="full")
    Image.new("L", (8, 8), 96).save(folder / "gray-400.avif", quality=95, subsampling="4:0:0")


if __name__ == "__main__":
    main(sys.argv[1])
