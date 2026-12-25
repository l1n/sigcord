Recorded once from OpenFreeMap (https://openfreemap.org) for tests and the
demo, which never go online:

- `liberty-style.json`: the `liberty` style, trimmed to its `version` and
  `sources` (all we read).
- `planet-tilejson.json`: the TileJSON its vector source points to, trimmed.
- `14-x-y.pbf.gz`: four zoom-14 vector tiles around San Francisco's Marina
  (x 2618-2619, y 6330-6331), gzipped.

- `demo/z-x-y.pbf.gz`: fourteen more for the demo, from the planet of
  2026-12-20: Dolores Park, San Francisco, the Bay, Lisbon and the world.
  Changed from what was served: only the layers, kinds and tags we draw
  are kept, and only one name for each place, as every copy of the app
  carries them.

For the tests alone, from what the live service sent on 2026-12-23 (the
planet of 2026-12-20):

- `2-1-1`: a quarter of the world, trimmed to its `place` and `boundary`
  layers and the tags we read.
- `9-511-279` and `9-0-279`: Taveuni, Fiji, on either side of the 180th
  meridian. `9-292-109`: the North Cape. `14-200-8000`: open ocean.

Map data © OpenStreetMap contributors, under the Open Database License
(https://www.openstreetmap.org/copyright). Tiles © OpenMapTiles
(https://openmaptiles.org), served by OpenFreeMap.
