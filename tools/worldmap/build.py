#!/usr/bin/env python3
"""Builds `assets/radio/world.bin`, the Radio page's world map, from Natural
Earth's 1:110m countries (public domain):

    curl -L -o ne_110m_admin_0_countries.geojson \
      https://raw.githubusercontent.com/nvkelso/natural-earth-vector/master/geojson/ne_110m_admin_0_countries.geojson
    python3 -I tools/worldmap/build.py ne_110m_admin_0_countries.geojson assets/radio/world.bin

The format (little-endian), read by `src/radio/map.rs`:

    u16 countries
    per country:
      2 bytes   ISO 3166-1 alpha-2 code ("--" when it has none)
      u8 + utf8 English name (Natural Earth's short one)
      u8 + utf8 Portuguese name
      i16 i16   label longitude, latitude (hundredths of a degree)
      u16       rings
      per ring: u16 points, then i16 i16 longitude, latitude per point
"""

import json
import struct
import sys

# Places Natural Earth gives no code of their own: the country they are in.
FALLBACK = {"CYN": "CY", "SOL": "SO"}


def code(props):
    for key in ("ISO_A2_EH", "ISO_A2"):
        value = props.get(key) or "-99"
        if value != "-99":
            return value
    return FALLBACK.get(props.get("ADM0_A3"), "--")


def text(value):
    raw = (value or "").encode("utf-8")[:255]
    return struct.pack("<B", len(raw)) + raw


def deg(value):
    return max(-32768, min(32767, round(value * 100)))


def main(src, dst):
    features = json.load(open(src, encoding="utf-8"))["features"]
    out = bytearray(struct.pack("<H", len(features)))
    for feature in features:
        props = feature["properties"]
        geometry = feature["geometry"]
        polygons = geometry["coordinates"] if geometry["type"] == "MultiPolygon" else [geometry["coordinates"]]
        rings = [ring for polygon in polygons for ring in polygon]
        out += code(props).encode("ascii")[:2]
        out += text(props.get("NAME") or props.get("NAME_EN"))
        out += text(props.get("NAME_PT") or props.get("NAME"))
        out += struct.pack("<hh", deg(props.get("LABEL_X", 0)), deg(props.get("LABEL_Y", 0)))
        out += struct.pack("<H", len(rings))
        for ring in rings:
            out += struct.pack("<H", len(ring))
            for lon, lat in ring:
                out += struct.pack("<hh", deg(lon), deg(lat))
    with open(dst, "wb") as f:
        f.write(out)
    print(f"{dst}: {len(features)} countries, {len(out)} bytes")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
