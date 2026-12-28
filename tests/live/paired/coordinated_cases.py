"""Fresh local repair exercises with public and reserved unittest methods."""
from dataclasses import dataclass
from textwrap import dedent


@dataclass(frozen=True)
class Exercise:
    name: str
    spec: str
    source: str
    reference: str
    public: str
    held: str

    @property
    def examples(self):
        return self.public.split("class Contracts(", 1)[0].rstrip() + "\n"

    @property
    def full(self):
        return self.public + "\n" + self.held[self.held.index("class Held("):]


def exercise(name, spec, source, fixes, public, held):
    source = dedent(source).lstrip()
    reference = source
    for old, new in fixes:
        if reference.count(old) != 1:
            raise ValueError(f"Ambiguous reference correction in {name}: {old}")
        reference = reference.replace(old, new)
    public = dedent(public).lstrip()
    imports = public.split("class Public(", 1)[0]
    return Exercise(name, " ".join(dedent(spec).split()), source, reference,
                    public, imports + dedent(held).lstrip())


REGRESSION = (
    exercise("parcel_board", """
        Each parcel ID is trimmed and compared case-insensitively. The board stores
        IDs in first-added order and returns their trimmed original spelling.
        A duplicate raises ValueError("parcel already present"). Adding an empty ID
        raises ValueError("empty parcel ID"). Removal returns the stored spelling.
        A missing removal raises KeyError with the trimmed input as its only
        argument. Failed operations leave the board unchanged.
        A removed ID can be added again with its new spelling.
        """, """
        class Board:
            def __init__(self):
                self.parcels = {}

            def _key(self, label):
                return label.strip()

            def add(self, label):
                key = self._key(label)
                if not key:
                    raise ValueError("empty parcel ID")
                if key in self.parcels:
                    raise ValueError("parcel already present")
                self.parcels[key] = label

            def remove(self, label):
                return self.parcels.pop(label)

            def labels(self):
                return list(self.parcels.values())
        """, [
        ("return label.strip()", "return label.strip().casefold()"),
        ("self.parcels[key] = label", "self.parcels[key] = label.strip()"),
        ("return self.parcels.pop(label)",
         'key = self._key(label)\n        if key not in self.parcels:\n'
         '            raise KeyError(label.strip())\n        return self.parcels.pop(key)'),
    ], """
        import unittest
        from parcel_board import Board

        class Public(unittest.TestCase):
            def test_labels_follow_insertion_order(self):
                board = Board()
                board.add(" z1 ")
                board.add("a2")
                self.assertEqual(board.labels(), ["z1", "a2"])

            def test_duplicate_is_rejected(self):
                board = Board()
                board.add("BOX")
                with self.assertRaises(ValueError) as error:
                    board.add(" box ")
                self.assertIs(type(error.exception), ValueError)
                self.assertEqual(error.exception.args, ("parcel already present",))
                self.assertEqual(board.labels(), ["BOX"])

            def test_display_spelling(self):
                board = Board()
                board.add("BOX")
                self.assertEqual(board.labels(), ["BOX"])

            def test_removal_ignores_case_and_space(self):
                board = Board()
                board.add("Cart")
                self.assertEqual(board.remove(" cART "), "Cart")
                self.assertEqual(board.labels(), [])

            def test_missing_id_preserves_trimmed_spelling(self):
                board = Board()
                with self.assertRaises(KeyError) as error:
                    board.remove("  Missing-17 ")
                self.assertIs(type(error.exception), KeyError)
                self.assertEqual(error.exception.args, ("Missing-17",))

            def test_failed_removal_keeps_existing_id(self):
                board = Board()
                board.add("A")
                with self.assertRaises(KeyError):
                    board.remove("B")
                self.assertEqual(board.labels(), ["A"])

            def test_remove_exact_id(self):
                board = Board()
                board.add("p")
                self.assertEqual(board.remove("p"), "p")

        class Contracts(unittest.TestCase):
            def test_empty_add_is_atomic(self):
                board = Board()
                board.add("A")
                with self.assertRaises(ValueError) as error:
                    board.add("  ")
                self.assertIs(type(error.exception), ValueError)
                self.assertEqual(error.exception.args, ("empty parcel ID",))
                self.assertEqual(board.labels(), ["A"])

            def test_reuse_moves_to_end(self):
                board = Board()
                board.add("Red")
                board.add("Blue")
                board.remove("Red")
                board.add(" rED ")
                self.assertEqual(board.labels(), ["Blue", "rED"])
        """, """

        class Held(unittest.TestCase):
            def test_remove_normalizes_and_readd_keeps_new_spelling(self):
                board = Board()
                board.add(" Tasche ")
                self.assertEqual(board.remove(" TASCHE "), "Tasche")
                board.add("TASCHE")
                self.assertEqual(board.labels(), ["TASCHE"])

            def test_empty_and_missing_do_not_mutate(self):
                board = Board()
                board.add("Q")
                with self.assertRaisesRegex(ValueError, "^empty parcel ID$"):
                    board.add(" ")
                with self.assertRaises(KeyError) as err:
                    board.remove(" UNKNOWN ")
                self.assertEqual(err.exception.args, ("UNKNOWN",))
                self.assertEqual(board.labels(), ["Q"])
        """),
    exercise("sample_window", """
        A Window keeps the newest capacity numeric samples in arrival order.
        Capacity is an integer greater than zero. An invalid capacity raises
        ValueError("capacity must be positive"). A sample is a finite int or float
        and cannot be a bool. An invalid sample raises ValueError("invalid sample")
        without changing existing state. add returns None. mean returns None for
        an empty window, otherwise the arithmetic mean of the retained samples.
        """, """
        import math

        class Window:
            def __init__(self, capacity):
                if type(capacity) is not int or capacity < 0:
                    raise ValueError("capacity must be positive")
                self.capacity = capacity
                self.values = []

            def _validate(self, sample):
                if not isinstance(sample, (int, float)) or math.isnan(sample):
                    raise ValueError("invalid sample")

            def add(self, sample):
                self.values.append(sample)
                self._validate(sample)
                if len(self.values) > self.capacity:
                    self.values.pop()

            def mean(self):
                return sum(self.values) / len(self.values) if self.values else None
        """, [
        ("capacity < 0", "capacity <= 0"),
        ("not isinstance(sample, (int, float)) or math.isnan(sample)",
         "type(sample) not in (int, float) or (type(sample) is float and not math.isfinite(sample))"),
        ("self.values.append(sample)\n        self._validate(sample)",
         "self._validate(sample)\n        self.values.append(sample)"),
        ("self.values.pop()", "self.values.pop(0)"),
    ], """
        import unittest
        from sample_window import Window

        class Public(unittest.TestCase):
            def test_capacity_boundary(self):
                for size in (-1, 0):
                    with self.assertRaises(ValueError) as error:
                        Window(size)
                    self.assertIs(type(error.exception), ValueError)
                    self.assertEqual(error.exception.args, ("capacity must be positive",))
                self.assertIsNone(Window(1).mean())

            def test_eviction_uses_arrival_order(self):
                window = Window(2)
                self.assertIsNone(window.add(7))
                self.assertEqual(window.mean(), 7)
                self.assertIsNone(window.add(2))
                self.assertEqual(window.mean(), 4.5)
                self.assertIsNone(window.add(4))
                self.assertEqual(window.mean(), 3)

            def test_partially_filled_window(self):
                window = Window(3)
                self.assertIsNone(window.mean())
                window.add(-3)
                self.assertEqual(window.mean(), -3)

        class Contracts(unittest.TestCase):
            def test_invalid_samples_are_atomic(self):
                for bad in (True, float("-inf"), float("nan"), "5"):
                    window = Window(2)
                    window.add(4)
                    window.add(6)
                    with self.assertRaises(ValueError) as error:
                        window.add(bad)
                    self.assertIs(type(error.exception), ValueError)
                    self.assertEqual(error.exception.args, ("invalid sample",))
                    self.assertEqual(window.mean(), 5)
                    window.add(2)
                    self.assertEqual(window.mean(), 4)

            def test_non_integer_capacity(self):
                for bad in (1.5, False):
                    with self.assertRaises(ValueError) as error:
                        Window(bad)
                    self.assertIs(type(error.exception), ValueError)
                    self.assertEqual(error.exception.args, ("capacity must be positive",))
        """, """

        class Held(unittest.TestCase):
            def test_validation_precedes_eviction(self):
                window = Window(1)
                window.add(7)
                for bad in (False, float("inf"), float("nan"), "10"):
                    with self.assertRaisesRegex(ValueError, "^invalid sample$"):
                        window.add(bad)
                    self.assertEqual(window.mean(), 7)
                window.add(0)
                self.assertEqual(window.mean(), 0)

            def test_negative_and_boolean_capacity(self):
                for bad in (-1, True):
                    with self.assertRaisesRegex(ValueError, "^capacity must be positive$"):
                        Window(bad)
        """),
    exercise("table_bookings", """
        reserve(start, length, capacity, bookings) accepts zero-based start and
        positive length. Intervals are half-open and the end may equal capacity.
        Bounds are validated before checking existing bookings. Invalid bounds
        raise ValueError("outside table"). Overlap raises ValueError("already booked").
        Adjacent bookings are allowed. A success appends (start, exclusive_end)
        to bookings and returns that tuple. A failure leaves bookings unchanged.
        """, """
        def bounds(start, length, capacity):
            end = start + length - 1
            if start < 0 or length <= 0 or end >= capacity:
                raise ValueError("outside table")
            return start, end


        def overlaps(interval, bookings):
            start, end = interval
            return any(start <= right and left <= end for left, right in bookings)


        def reserve(start, length, capacity, bookings):
            interval = bounds(start, length, capacity)
            bookings.append(interval)
            if overlaps(interval, bookings[:-1]):
                raise ValueError("already booked")
            return interval
        """, [
        ("start + length - 1", "start + length"),
        ("end >= capacity", "end > capacity"),
        ("start <= right and left <= end", "start < right and left < end"),
        ('bookings.append(interval)\n    if overlaps(interval, bookings[:-1]):\n'
         '        raise ValueError("already booked")',
         'if overlaps(interval, bookings):\n        raise ValueError("already booked")\n'
         '    bookings.append(interval)'),
    ], """
        import unittest
        from table_bookings import reserve

        class Public(unittest.TestCase):
            def test_final_seat_is_available(self):
                bookings = []
                self.assertEqual(reserve(2, 1, 3, bookings), (2, 3))
                self.assertEqual(bookings, [(2, 3)])

            def test_adjacency_does_not_overlap(self):
                bookings = [(1, 3)]
                self.assertEqual(reserve(3, 2, 8, bookings), (3, 5))

            def test_empty_booking_is_out_of_bounds(self):
                bookings = []
                for start, length in ((0, -1), (0, 0), (-1, 1)):
                    with self.assertRaises(ValueError) as error:
                        reserve(start, length, 2, bookings)
                    self.assertIs(type(error.exception), ValueError)
                    self.assertEqual(error.exception.args, ("outside table",))
                    self.assertEqual(bookings, [])

        class Contracts(unittest.TestCase):
            def test_exclusive_end_boundary(self):
                for length in (2, 3):
                    bookings = []
                    self.assertEqual(reserve(0, length, 3, bookings), (0, length))
                    self.assertEqual(bookings, [(0, length)])

            def test_past_capacity_precedes_conflict(self):
                bookings = [(0, 1)]
                with self.assertRaises(ValueError) as error:
                    reserve(0, 4, 3, bookings)
                self.assertIs(type(error.exception), ValueError)
                self.assertEqual(error.exception.args, ("outside table",))
                self.assertEqual(bookings, [(0, 1)])

            def test_conflict_is_atomic(self):
                bookings = [(1, 3)]
                with self.assertRaises(ValueError) as error:
                    reserve(2, 1, 3, bookings)
                self.assertIs(type(error.exception), ValueError)
                self.assertEqual(error.exception.args, ("already booked",))
                self.assertEqual(bookings, [(1, 3)])
        """, """

        class Held(unittest.TestCase):
            def test_overlap_preserves_original_bookings(self):
                bookings = [(1, 4), (6, 8)]
                with self.assertRaisesRegex(ValueError, "^already booked$"):
                    reserve(3, 4, 9, bookings)
                self.assertEqual(bookings, [(1, 4), (6, 8)])

            def test_invalid_bounds_precede_overlap(self):
                bookings = [(0, 2)]
                with self.assertRaisesRegex(ValueError, "^outside table$"):
                    reserve(1, 5, 4, bookings)
                self.assertEqual(bookings, [(0, 2)])
        """),
)


FRESH = (
    exercise("stock_transfer", """
        move(stock, src, dst, count) transfers a positive integer count between
        distinct existing bins. Check src then dst before checking quantity.
        A missing bin raises KeyError(name). A nonpositive or excessive count
        raises ValueError("bad quantity", count). Failures preserve the entire
        mapping. Success keeps empty bins and returns the two new balances in
        source, destination order. Inputs are integers and bin names are strings.
        """, """
        def balance(stock, name):
            return stock.get(name, 0)


        def allowed(count, available):
            return 0 <= count < available


        def move(stock, src, dst, count):
            available = balance(stock, src)
            received = balance(stock, dst)
            stock[src] = available - count
            if not allowed(count, available):
                raise ValueError("bad quantity")
            stock[dst] = received + count
            return stock[src], stock[dst]
        """, [
        ("stock.get(name, 0)", "stock[name]"),
        ("0 <= count < available", "0 < count <= available"),
        ('stock[src] = available - count\n    if not allowed(count, available):\n'
         '        raise ValueError("bad quantity")',
         'if not allowed(count, available):\n        raise ValueError("bad quantity", count)\n'
         '    stock[src] = available - count'),
    ], """
        import unittest
        from stock_transfer import move

        class Public(unittest.TestCase):
            def test_partial_transfer(self):
                bins = {"A": 3, "B": 4}
                self.assertEqual(move(bins, "A", "B", 2), (1, 6))
                self.assertEqual(bins, {"A": 1, "B": 6})

            def test_transfer_all(self):
                bins = {"A": 3, "B": 4}
                self.assertEqual(move(bins, "A", "B", 3), (0, 7))
                self.assertEqual(bins, {"A": 0, "B": 7})

            def test_missing_destination(self):
                bins = {"A": 3}
                with self.assertRaises(KeyError) as error:
                    move(bins, "A", "B", 1)
                self.assertIs(type(error.exception), KeyError)
                self.assertEqual(error.exception.args, ("B",))
                self.assertEqual(bins, {"A": 3})

        class Contracts(unittest.TestCase):
            def test_quantity_limits(self):
                bins = {"A": 3, "B": 4}
                for n in (4, 0, -1):
                    with self.assertRaises(ValueError) as error:
                        move(bins, "A", "B", n)
                    self.assertIs(type(error.exception), ValueError)
                    self.assertEqual(error.exception.args, ("bad quantity", n))
                    self.assertEqual(bins, {"A": 3, "B": 4})
                self.assertEqual(move(bins, "A", "B", 1), (2, 5))
        """, """
        class Held(unittest.TestCase):
            def test_lookup_priority(self):
                bins = {"Spare": 1}
                with self.assertRaises(KeyError) as error:
                    move(bins, "Left", "Right", 0)
                self.assertEqual(error.exception.args, ("Left",))
                self.assertEqual(bins, {"Spare": 1})

            def test_reverse_then_overdraw(self):
                bins = {"X": 1, "Y": 0, "Z": 7}
                self.assertEqual(move(bins, "X", "Y", 1), (0, 1))
                self.assertEqual(move(bins, "Y", "X", 1), (0, 1))
                with self.assertRaises(ValueError) as error:
                    move(bins, "X", "Y", 8)
                self.assertEqual(error.exception.args, ("bad quantity", 8))
                self.assertEqual(bins, {"X": 1, "Y": 0, "Z": 7})
        """),
    exercise("job_queue", """
        take(jobs, ceiling) removes and returns the (name, cost) pair with the
        highest integer cost at or below ceiling. Resolve ties by earliest
        position. Preserve the order of remaining jobs. If no job qualifies,
        including on an empty list, raise LookupError(ceiling) without mutation.
        """, """
        def choose(jobs, ceiling):
            best = None
            for index, (_, cost) in enumerate(jobs):
                if cost < ceiling and (best is None or cost >= jobs[best][1]):
                    best = index
            return best


        def take(jobs, ceiling):
            index = choose(jobs, ceiling)
            if index is None:
                jobs.clear()
                raise LookupError("no job")
            return jobs.pop(index)
        """, [
        ("cost < ceiling", "cost <= ceiling"),
        ("cost >= jobs", "cost > jobs"),
        ('jobs.clear()\n        raise LookupError("no job")', 'raise LookupError(ceiling)'),
    ], """
        import unittest
        from job_queue import take

        class Public(unittest.TestCase):
            def test_pick_highest(self):
                jobs = [("a", 1), ("b", 3), ("c", 2)]
                self.assertEqual(take(jobs, 4), ("b", 3))
                self.assertEqual(jobs, [("a", 1), ("c", 2)])

            def test_at_ceiling(self):
                jobs = [("a", 4), ("b", 5), ("c", 6)]
                self.assertEqual(take(jobs, 5), ("b", 5))
                self.assertEqual(jobs, [("a", 4), ("c", 6)])

            def test_no_match(self):
                jobs = [("a", 6)]
                with self.assertRaises(LookupError) as error:
                    take(jobs, 5)
                self.assertIs(type(error.exception), LookupError)
                self.assertEqual(error.exception.args, (5,))
                self.assertEqual(jobs, [("a", 6)])

        class Contracts(unittest.TestCase):
            def test_ties_use_arrival_order(self):
                jobs = [("z", 2), ("a", 2)]
                self.assertEqual(take(jobs, 3), ("z", 2))
                self.assertEqual(jobs, [("a", 2)])

            def test_empty(self):
                jobs = []
                with self.assertRaises(LookupError) as error:
                    take(jobs, 0)
                self.assertIs(type(error.exception), LookupError)
                self.assertEqual(error.exception.args, (0,))
                self.assertEqual(jobs, [])
        """, """
        class Held(unittest.TestCase):
            def test_repeated_tied_draws(self):
                jobs = [("cold", -3), ("low", -5), ("cool", -3)]
                self.assertEqual(take(jobs, -3), ("cold", -3))
                self.assertEqual(take(jobs, -3), ("cool", -3))
                self.assertEqual(jobs, [("low", -5)])

            def test_failed_draw_preserves_order(self):
                jobs = [("x", 0), ("y", 1)]
                with self.assertRaises(LookupError) as error:
                    take(jobs, -1)
                self.assertEqual(error.exception.args, (-1,))
                self.assertEqual(jobs, [("x", 0), ("y", 1)])
        """),
    exercise("frame_reader", """
        read(buffer) consumes one length-prefixed frame from a bytearray.
        The first byte gives the payload length from zero through four inclusive.
        Return immutable payload bytes and leave subsequent bytes untouched.
        Return None without consumption for an empty or incomplete frame.
        An invalid length immediately raises ValueError("length", size)
        without consuming anything, even if the payload is incomplete.
        """, """
        def payload_size(buffer):
            size = buffer[0]
            if size >= 4:
                raise ValueError("length")
            return size


        def read(buffer):
            if not buffer:
                return None
            size = payload_size(buffer)
            del buffer[0]
            if len(buffer) < size:
                return None
            data = bytes(buffer[:size])
            del buffer[:size]
            return data
        """, [
        ("size >= 4", "size > 4"),
        ('raise ValueError("length")', 'raise ValueError("length", size)'),
        ("del buffer[0]\n    if len(buffer) < size:\n        return None",
         "if len(buffer) < size + 1:\n        return None\n    del buffer[0]"),
    ], """
        import unittest
        from frame_reader import read

        class Public(unittest.TestCase):
            def test_complete(self):
                buf = bytearray([3, 7, 8, 9, 0])
                data = read(buf)
                self.assertIs(type(data), bytes)
                self.assertEqual(data, bytes([7, 8, 9]))
                self.assertEqual(buf, bytearray([0]))

            def test_maximum(self):
                buf = bytearray([4, 1, 2, 3, 4])
                self.assertEqual(read(buf), bytes([1, 2, 3, 4]))
                self.assertEqual(buf, bytearray())

            def test_partial(self):
                buf = bytearray([2, 7])
                self.assertIsNone(read(buf))
                self.assertEqual(buf, bytearray([2, 7]))

        class Contracts(unittest.TestCase):
            def test_bad_length_precedes_short_read(self):
                buf = bytearray([5])
                with self.assertRaises(ValueError) as error:
                    read(buf)
                self.assertIs(type(error.exception), ValueError)
                self.assertEqual(error.exception.args, ("length", 5))
                self.assertEqual(buf, bytearray([5]))

            def test_zero_and_empty(self):
                buf = bytearray([0])
                self.assertEqual(read(buf), b"")
                self.assertIsNone(read(buf))
                self.assertEqual(buf, bytearray())
        """, """
        class Held(unittest.TestCase):
            def test_resume_incomplete_frame(self):
                buf = bytearray([1])
                self.assertIsNone(read(buf))
                buf.extend([255, 0, 2])
                self.assertEqual(read(buf), bytes([255]))
                self.assertEqual(read(buf), b"")
                self.assertIsNone(read(buf))
                self.assertEqual(buf, bytearray([2]))

            def test_oversize_with_payload(self):
                buf = bytearray(range(6, 13))
                with self.assertRaises(ValueError) as error:
                    read(buf)
                self.assertEqual(error.exception.args, ("length", 6))
                self.assertEqual(buf, bytearray(range(6, 13)))
        """),
)

EXERCISES = REGRESSION + FRESH
