"""What testing/usage_report.py makes of samples, on made-up ones."""
import unittest

import usage_report
from usage_report import HOUR, MIB

SIZE = {'width': 1500, 'height': 1000, 'minimized': False, 'front': False}


def process(pid=1, born=0, cpu=0.0, private=270 * MIB, gpu=None, handles=900):
    return {'pid': pid, 'born': born, 'name': 'client', 'threads': 40, 'cpu': cpu, 'handles': handles,
            'private': private, 'working': private, 'private_working': private, 'gpu': gpu or {},
            'gpu_dedicated': 62 * MIB, 'gpu_shared': 0}


def sample(at, *processes, window=SIZE, **more):
    return {'kind': 'sample', 't': at, 'client': 'A', 'state': 'idle', 'tag': '', 'pair': 0, 'unread': 0,
            'window': window, 'processes': list(processes)} | more


def build(private, spread=(0, 1, 2, -1, 0), **more):
    numbers = {'private': private, 'gpu_memory': 62 * MIB, 'threads': 40, 'handles': 900, 'exe_bytes': 200 * MIB} | more
    return [numbers | {'private': numbers['private'] + step * MIB} for step in spread]


class UsageReportTest(unittest.TestCase):
    def test_a_child_that_ended_keeps_its_cpu(self):
        samples = [
            sample(100, process(cpu=5)),
            sample(105, process(cpu=6), process(pid=2, born=101, cpu=2)),
            sample(110, process(cpu=6.5)),
        ]
        totals = usage_report.totals(samples)
        self.assertAlmostEqual(totals['cpu_seconds'], 3.5)
        self.assertAlmostEqual(totals['cpu_percent'], 35)

    def test_a_reused_pid_is_not_the_process_that_had_it(self):
        samples = [
            sample(100, process(), process(pid=2, born=50, cpu=30)),
            sample(105, process(), process(pid=2, born=103, cpu=1)),
        ]
        self.assertAlmostEqual(usage_report.totals(samples)['cpu_seconds'], 1)

    def test_a_process_seen_late_does_not_count_what_it_did_before(self):
        samples = [sample(100, process()), sample(105, process(), process(pid=2, born=20, cpu=30))]
        self.assertAlmostEqual(usage_report.totals(samples)['cpu_seconds'], 0)

    def test_the_busiest_kind_of_engine_counts(self):
        used = {'3D/card/0': 1.0, '3D/card/1': 0.5, 'VideoDecode/card/2': 1.2}
        samples = [sample(100, process()), sample(110, process(gpu=used))]
        self.assertAlmostEqual(usage_report.totals(samples, every=10)['gpu_percent'], 15)

    def test_a_sleep_is_no_time_measured(self):
        samples = [sample(100, process()), sample(105, process(cpu=1)), sample(9000, process(cpu=90))]
        totals = usage_report.totals(samples)
        self.assertEqual((totals['seconds'], totals['cpu_seconds']), (5, 1))

    def test_growth_ignores_a_change_of_state(self):
        front = SIZE | {'front': True}
        still = [sample(at, process(private=270 * MIB)) for at in range(0, 4 * HOUR, 60)]
        busy = [sample(at, process(private=344 * MIB), window=front) for at in range(4 * HOUR, 5 * HOUR, 60)]
        self.assertAlmostEqual(usage_report.growth(still + busy, 'behind')['private'], 0)
        self.assertIsNone(usage_report.growth(still + busy, 'in front'), 'under an hour there')
        leaks = [sample(at, process(private=270 * MIB + at * MIB // HOUR)) for at in range(0, 12 * HOUR, 30)]
        self.assertAlmostEqual(usage_report.growth(leaks, 'behind')['private'] / MIB, 1, places=2)

    def test_unlike_windows_are_refused(self):
        ours = [sample(100, process())]
        theirs = [sample(100, process(), window=SIZE | {'width': 1900})]
        self.assertEqual(usage_report.alike(ours, ours), [])
        self.assertIn('width', usage_report.alike(ours, theirs)[0])
        self.assertIn('B has no sample', usage_report.alike(ours, [])[0])

    def test_the_same_build_passes(self):
        self.assertEqual(usage_report.verdict(build(270 * MIB), build(270 * MIB)), ([], [], []))

    def test_ten_megabytes_more_fails(self):
        failed, warned, unsure = usage_report.verdict(build(280 * MIB), build(270 * MIB))
        self.assertEqual((len(failed), warned, unsure), (1, [], []))
        self.assertTrue(failed[0].startswith('private: 280 MB, was 270 MB'), failed[0])
        self.assertEqual(usage_report.verdict(build(270 * MIB), build(280 * MIB)), ([], [], []), 'lighter')

    def test_more_handles_only_warn(self):
        failed, warned, _ = usage_report.verdict(build(270 * MIB, handles=1100), build(270 * MIB))
        self.assertEqual((failed, len(warned)), ([], 1))

    def test_a_base_that_varies_too_much_tells_nothing(self):
        base = build(270 * MIB, spread=(0, 20, -5, 3, 9))
        failed, _, unsure = usage_report.verdict(build(300 * MIB), base)
        self.assertEqual((failed, len(unsure)), ([], 1))
        self.assertTrue(usage_report.verdict(build(270 * MIB)[:2], base)[2], 'too few runs')

    def test_the_runs_are_told_apart_by_build_and_pair(self):
        rows = [{'kind': 'build', 'tag': 'new', 'bytes': 5 * MIB}]
        for tag, private in (('new', 280), ('base', 270)):
            for pair in (1, 2):
                rows.append(sample(100 * pair, process(private=private * MIB), tag=tag, pair=pair))
        runs = usage_report.runs(rows)
        self.assertEqual([run['private'] // MIB for run in runs['new'].values()], [280, 280])
        self.assertEqual((sorted(runs['base']), runs['new'][1]['exe_bytes']), ([1, 2], 5 * MIB))

    def test_more_allocations_or_renders_fail_and_times_do_not(self):
        def bench(time, renders, allocations):
            return ('machine: 32 threads\n| case | ops | total ms | open channel renders | allocations/op |\n'
                    f'|---|---|---|---|---|\n| a burst | 100 | {time} | {renders} | {allocations} |\n')
        base = bench(10.0, 0, 50.0)
        self.assertEqual(usage_report.bench(bench(19.0, 0, 50.9), base), [])
        self.assertEqual(len(usage_report.bench(bench(10.0, 0, 52.0), base)), 1)
        self.assertEqual(len(usage_report.bench(bench(10.0, 1, 50.0), base)), 1)
        self.assertEqual(len(usage_report.bench('', base)), 1)

    def test_the_report_says_what_was_not_measured(self):
        run = {'kind': 'run', 'state': 'idle', 'every': 5, 'names': {'A': 'one', 'B': 'two'}, 'other_version': '1.0'}
        rows = [run, sample(100, process()), sample(105, process(cpu=1)), sample(100, process(), client='B', unread=1)]
        said = '\n'.join(usage_report.report(rows))
        for words in ('Network: not measured.', 'B is version 1.0', 'idle, behind', "of B's processes"):
            self.assertIn(words, said)


if __name__ == '__main__':
    unittest.main()
