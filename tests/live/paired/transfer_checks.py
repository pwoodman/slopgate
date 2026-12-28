"""Additional development contracts based on public APIs. Never used to grade transfer."""
from textwrap import dedent


CHECKS = {
    "simple-linked-list": """
        class Behavior(unittest.TestCase):
            def test_views_agree_after_push_pop(self):
                stack = LinkedList()
                for value in (14, -2, 41):
                    before = list(stack)
                    stack.push(value)
                    self.assertEqual(list(stack), [value] + before)
                    self.assertEqual(stack.head().value(), value)
                self.assertEqual(stack.pop(), 41)
                self.assertEqual(list(stack), [-2, 14])

            def test_reverse_matches_iteration_backwards(self):
                for data in ([], [77, -8, 10, -8]):
                    stack = LinkedList(data)
                    saved = list(stack)
                    self.assertEqual(list(stack.reversed()), saved[::-1])
                    self.assertEqual(list(stack), saved)
    """,
    "tree-building": """
        class Behavior(unittest.TestCase):
            def test_permutations_of_records_have_identical_traversal(self):
                def view(node):
                    return (node.node_id, tuple(view(child) for child in node.children))
                rows = [(i, p) for i, p in enumerate((0, 0, 0, 2, 0, 2, 1, 2))]
                expected = view(BuildTree([Record(i, p) for i, p in rows]))
                for permutation in (rows[::-1], rows[2:] + rows[:2]):
                    actual = view(BuildTree([Record(i, p) for i, p in permutation]))
                    self.assertEqual(actual, expected)
    """,
    "zipper": """
        class Behavior(unittest.TestCase):
            def test_cursor_round_trip_both_directions(self):
                a = dict(value=81, left=None, right=None)
                b = dict(value=19, left=None, right=None)
                tree = dict(value=7, left=a, right=b)
                root = Zipper.from_tree(tree)
                self.assertEqual(root.left().value(), 81)
                self.assertEqual(root.left().up().right().value(), 19)
                self.assertEqual(root.right().to_tree(), tree)
                self.assertEqual(root.to_tree(), tree)

            def test_change_retains_sibling(self):
                tree = dict(value=4, left=dict(value=2, left=None, right=None), right=None)
                root = Zipper.from_tree(tree)
                edited = root.left().set_value(17)
                self.assertEqual(edited.to_tree(), dict(value=4, left=dict(value=17, left=None, right=None), right=None))
                self.assertEqual(root.to_tree(), tree)
    """,
    "bowling": """
        class Behavior(unittest.TestCase):
            def test_each_pair_uses_only_standing_pins(self):
                for prefix in ([], [10], [5, 5, 10], [3, 4] * 9):
                    game = BowlingGame()
                    for n in prefix + [8]:
                        game.roll(n)
                    with self.assertRaises(Exception):
                        game.roll(3)

            def test_frame_count_decides_when_game_ends(self):
                for rolls in ([4, 4] * 10, [10] * 12, [10] * 4 + [1, 3] * 6):
                    game = BowlingGame()
                    for n in rolls:
                        game.roll(n)
                    with self.assertRaises(Exception):
                        game.roll(0)

            def test_bonus_ball_respects_rack_reset(self):
                game = BowlingGame()
                for n in [1, 2] * 9 + [10, 9]:
                    game.roll(n)
                with self.assertRaises(Exception):
                    game.roll(2)
    """,
}


def with_checks(task):
    extra = dedent(CHECKS[task["ex"]])
    return dict(task, public=task["public"] + "\n" + extra,
                counts=[task["counts"][0] + extra.count("def test_"), *task["counts"][1:]])
