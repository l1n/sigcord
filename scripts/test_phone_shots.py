"""Which pictures ./dev shot --phone draws (phone_shots.py): the states'
file is right, and a name finds its states.

  python3 -I scripts/test_phone_shots.py"""

import re
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import phone_shots as p  # noqa: E402


class States(unittest.TestCase):
    def test_the_states_there_are(self):
        states = p.read(p.STATES.read_text())
        self.assertGreater(len(states), 20)

    def test_every_step_is_one_the_app_takes(self):
        dart = (p.APP / "shots/walk.dart").read_text()
        taken = set()
        for line in re.findall(r"^      case ('.*):$", dart, re.M):
            taken |= set(re.findall(r"'(\w+)'", line))
        self.assertEqual(taken, set(p.STEPS))

    def test_steps_and_what_isnt_one(self):
        self.assertEqual(p.read("[a]\ntap Home  # the first\n\ndown 3\n[b]\n"), {"a": [["tap", "Home"], ["down", "3"]], "b": []})
        for wrong in ("tap Home", "[a]\ntap", "[a]\nback now", "[a]\ndown far", "[a]\nfly", "[a]\n[a]"):
            with self.assertRaises(SystemExit, msg=wrong):
                p.read(wrong)

    def test_a_name_finds_its_states(self):
        states = dict.fromkeys(["dm", "dms", "poll-maker", "poll", "home"], [])
        self.assertEqual(p.pick(states, "dm"), ["dm"])
        self.assertEqual(p.pick(states, "maker,home"), ["poll-maker", "home"])
        self.assertEqual(p.pick(states, "hom"), ["home"])
        self.assertEqual(p.pick(states, "all"), list(states))
        with self.assertRaises(SystemExit):
            p.pick(states, "nothing")


if __name__ == "__main__":
    unittest.main()
