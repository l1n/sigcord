`places.bin`: the world's countries, their regions (states, provinces,
départements) and 7,300 cities, for naming where someone has been without
asking anyone (`friend_map::atlas`; docs/design/friend-map.md, Explored).

Made with Natural Earth (https://www.naturalearthdata.com), 5.2.0-pre, which
is in the public domain: from `ne_10m_admin_1_states_provinces` and
`ne_10m_populated_places_simple` in
https://github.com/nvkelso/natural-earth-vector (`geojson/`), by `make.py`
here, which simplifies borders to about 1.5 km and says the format.

Whose land is whose is Natural Earth's word: who runs it, not who claims it.
Ids are Natural Earth's (`ne_id`), so a newer file keeps what was visited.
