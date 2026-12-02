#!/usr/bin/env python3
"""Paint the close, minimise and zoom buttons of a window's title bar.

The app does not draw them itself (the system does, on a real window), so
pictures taken offscreen have them laid over: this writes them as raw RGBA,
80x28 points at the given scale, for ffmpeg to overlay at the top left.

    lights.py OUT [SCALE]
"""
import sys

scale = int(sys.argv[2]) if len(sys.argv) > 2 else 1
width, height, radius = 80 * scale, 28 * scale, 6.0 * scale
dots = [(20.0, (255, 95, 87)), (40.0, (254, 188, 46)), (60.0, (40, 200, 64))]
out = bytearray()
for y in range(height):
    for x in range(width):
        pixel = (0, 0, 0, 0)
        for cx, colour in dots:
            far = ((x + 0.5 - cx * scale) ** 2 + (y + 0.5 - 14.0 * scale) ** 2) ** 0.5
            cover = min(1.0, max(0.0, radius + 0.5 - far))
            if cover > 0:
                pixel = (*colour, round(255 * cover))
        out += bytes(pixel)
with open(sys.argv[1], "wb") as file:
    file.write(out)
