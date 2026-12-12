"""由定稿品牌图标源图生成 Tauri 所需的应用图标。

用法：
    python scripts/prepare-icons.py [源图路径]

源图默认取 assets-staging/ruststar/portrait.png，
也可以在命令行传入其他 1024x1024 品牌图标源图。

输出到 src-tauri/icons/。
"""

from __future__ import annotations

import sys
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_PORTRAIT = ROOT / "assets-staging" / "ruststar" / "portrait.png"
OUT = ROOT / "src-tauri" / "icons"

PNG_SIZES = {"32x32.png": 32, "128x128.png": 128, "128x128@2x.png": 256, "icon.png": 512}
ICO_SIZES = [16, 24, 32, 48, 64, 128, 256]

# 非方图源图的裁剪焦点：从中心略偏上开始裁一个正方形（对齐面部）。
# 源图本身是正方形时裁剪恒为恒等操作，此值不生效。
FOCUS_Y = 0.34


def load_source(path: Path) -> Image.Image:
    """打开源图：带透明通道则保留 RGBA，否则用 RGB。

    避免无条件 convert("RGB") 把带透明底的素材洗成白底。
    """
    source = Image.open(path)
    has_alpha = source.mode in ("RGBA", "LA", "PA") or (
        source.mode == "P" and "transparency" in source.info
    )
    return source.convert("RGBA" if has_alpha else "RGB")


def square(size: int, source: Image.Image) -> Image.Image:
    """把源图裁成正方形（若非方图）并缩放到指定尺寸。"""
    side = min(source.width, source.height)
    if (source.width, source.height) != (side, side):
        # 仅非方图需要裁剪；方图时裁剪是恒等操作，直接跳过。
        left = (source.width - side) // 2
        top = max(0, min(source.height - side, round(source.height * FOCUS_Y - side / 2)))
        source = source.crop((left, top, left + side, top + side))

    return source.resize((size, size), Image.LANCZOS)


def main() -> int:
    portrait = Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT_PORTRAIT
    if not portrait.is_file():
        raise SystemExit(f"缺少源图：{portrait}")

    source = load_source(portrait)
    OUT.mkdir(parents=True, exist_ok=True)

    for name, size in PNG_SIZES.items():
        square(size, source).save(OUT / name, "PNG", optimize=True)
        print(f"{name:<18}{size}x{size}")

    square(256, source).save(OUT / "icon.ico", sizes=[(s, s) for s in ICO_SIZES])
    print(f"{'icon.ico':<18}{len(ICO_SIZES)} sizes")

    return 0


if __name__ == "__main__":
    sys.exit(main())
