"""Helper to resize pixel-art sprites cleanly with nearest-neighbor resampling."""
import sys
from pathlib import Path
from PIL import Image


def process_sprite(src_path: str, dst_path: str, size: int = 32, strip_bg: bool = False) -> None:
    img = Image.open(src_path).convert("RGBA")
    if strip_bg:
        bg = img.getpixel((0, 0))
        pixels = img.load()
        for y in range(img.height):
            for x in range(img.width):
                r, g, b, a = pixels[x, y]
                if abs(r - bg[0]) < 18 and abs(g - bg[1]) < 18 and abs(b - bg[2]) < 18:
                    pixels[x, y] = (0, 0, 0, 0)
    resized = img.resize((size, size), Image.Resampling.NEAREST)
    Path(dst_path).parent.mkdir(parents=True, exist_ok=True)
    resized.save(dst_path)
    print(f"Saved {size}x{size} sprite -> {dst_path}")


if __name__ == "__main__":
    if len(sys.argv) < 3:
        print("Usage: python pixel_sprite.py <src> <dst> [size=32] [--strip-bg]")
        sys.exit(1)
    src = sys.argv[1]
    dst = sys.argv[2]
    sz = int(sys.argv[3]) if len(sys.argv) > 3 and sys.argv[3].isdigit() else 32
    strip = "--strip-bg" in sys.argv
    process_sprite(src, dst, sz, strip)
