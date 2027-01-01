#!/usr/bin/env python3
"""Tests scripts/ci/budgets.py. Run: python3 -B scripts/ci/test_budgets.py"""

import unittest

import budgets


def runs(*seconds):
    return [
        [{"id": n, "started_at": "2027-01-01T00:00:00Z", "completed_at": f"2027-01-01T00:{s // 60:02}:{s % 60:02}Z"}]
        for n, s in enumerate(seconds)
    ]


def log(passed, ignored=0):
    return lambda _job: (
        f"2027-01-01T00:00:00Z test result: \x1b[32mok\x1b[0m. {passed - 3} passed; 0 failed; {ignored} ignored; 0 measured\n"
        "test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured\n"
    )


class Budgets(unittest.TestCase):
    def over(self, budget, done, log=None):
        return budgets.compare("a", budget, done, log)[0]

    def test_time(self):
        self.assertEqual(self.over({"seconds": 100}, runs(90, 90, 90, 900, 900)), [])
        self.assertEqual(len(self.over({"seconds": 100}, runs(90, 90, 120, 120, 120))), 1)
        self.assertEqual(self.over({"seconds": 100}, runs(900, 900)), [], "too few runs to say")

    def test_fewer_tests(self):
        self.assertEqual(self.over({"tests": 50}, runs(9), log(50)), [])
        self.assertEqual(len(self.over({"tests": 50}, runs(9), log(49))), 1)
        self.assertEqual(len(self.over({"tests": 50}, runs(9), log(50, ignored=1))), 1)
        self.assertEqual(self.over({"tests": 50, "ignored": 1}, runs(9), log(50, ignored=1)), [])
        # Another way to print results must be noticed, not taken for zero of zero.
        self.assertEqual(len(self.over({"tests": 50}, runs(9), lambda _: "50 tests run: 50 passed")), 1)

    def test_a_branch_that_tries_something(self):
        def of(*passed):
            return lambda job: log(passed[job])(job)

        self.assertEqual(len(self.over({"tests": 50}, runs(9, 9, 9), of(10, 50, 50))), 1, "after a merge")
        for passed, wrong in (((10, 50, 50), 0), ((10, 10, 50), 1), ((50, 10, 10), 1), ((10,), 1), ((10, 50), 1)):
            over = budgets.compare("a", {"tests": 50}, runs(*[9] * len(passed)), of(*passed), 3)[0]
            self.assertEqual(len(over), wrong, passed)

    def test_a_job_that_is_gone(self):
        self.assertEqual(len(self.over({"seconds": 9}, [])), 1)
        self.assertEqual(self.over({"seconds": 9, "sometimes": True}, []), [])

    def test_parts(self):
        def job(name, *labels, conclusion="success"):
            return {"name": name, "labels": list(labels), "conclusion": conclusion}

        jobs = [job("macos", "macos-15"), job("macos-universal"), job("test (0)"), job("test (1)")]
        self.assertEqual(budgets.parts("macos", jobs), jobs[:1])
        self.assertEqual(budgets.parts("macos on macos-15", jobs), jobs[:1])
        self.assertEqual(budgets.parts("macos on ours", jobs), [])
        self.assertEqual(budgets.parts("test", jobs), jobs[2:])
        # Half of the tests would look like too few.
        self.assertEqual(budgets.parts("test", [jobs[2], job("test (1)", conclusion="skipped")]), [])

    def test_a_matrix_is_one_job(self):
        both = [runs(50)[0] + runs(90)[0]]
        self.assertEqual(self.over({"tests": 100}, both, log(50)), [])
        self.assertEqual(len(self.over({"tests": 101}, both, log(50))), 1)
        self.assertEqual(len(self.over({"seconds": 80}, both * 5)), 1)

    def test_programs_at_once_are_not_counted_twice(self):
        end = "24 test programs: 50 tests passed, 1 ignored. 0 failures, doc tests included, in 91.2 s\n"
        self.assertEqual(budgets.count(log(50, ignored=1)(0) + end), (50, 1))

    def test_flutter(self):
        self.assertEqual(budgets.count("##[notice]🎉 145 tests passed.\n"), (145, 0))
        self.assertEqual(budgets.count("🎉 140 tests passed, 5 skipped.\n"), (140, 5))

    def test_tightening_never_loosens(self):
        slow = budgets.compare("a", {"seconds": 100, "tests": 50}, runs(*[200] * 5), log(10))[1]
        self.assertEqual(slow, {"seconds": 100, "tests": 50})
        fast = budgets.compare("a", {"seconds": 100, "tests": 50}, runs(*[50] * 5), log(200))[1]
        self.assertEqual(fast, {"seconds": 65, "tests": 198})


if __name__ == "__main__":
    unittest.main()
