#!/usr/bin/env python3
"""Makes this folder's reaper_bridge.lua from the stock host bridge script: that file with ext.lua spliced in before
`local function parse`. Run again after the stock script changes. The stock script (its path in REAPER_BRIDGE_LUA) is only read."""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
STOCK = os.environ.get("REAPER_BRIDGE_LUA")
if not STOCK:
    sys.exit("set REAPER_BRIDGE_LUA to the path of the stock reaper_bridge.lua")

stock = open(STOCK, encoding="utf-8").read()
ext = open(os.path.join(HERE, "ext.lua"), encoding="utf-8").read()
marker = "local function parse(text)"
if stock.count(marker) != 1:
    sys.exit("the stock bridge has changed: no single `%s`" % marker)
out = stock.replace(marker, "-- ===== round 2 additions (ext.lua) =====\n" + ext + "\n-- ===== end of additions =====\n\n" + marker)
open(os.path.join(HERE, "reaper_bridge.lua"), "w", encoding="utf-8").write(out)
print("wrote", os.path.join(HERE, "reaper_bridge.lua"), len(out), "bytes")
