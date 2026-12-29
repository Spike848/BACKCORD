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


# Milliseconds to the first frame of eight real starts of one build, twice.
STARTS = [256, 258, 262, 265, 265, 275, 287, 342] * 2


def measured(tag, private=170, frames=(), window=SIZE, odd=None, **more):
    """The rows of five runs of a build, and of its starts after a cold one.
    `odd` is the window's size in some of the runs, by their number."""
    rows = [{'kind': 'build', 'tag': tag, 'bytes': 200 * MIB}]
    for pair in range(1, 6):
        here = window | dict(zip(('width', 'height'), (odd or {}).get(pair, (1500, 1000))))
        rows += [sample(at, process(private=private * MIB, **more), tag=tag, pair=pair, window=here) for at in (100, 105)]
    for pair, frame in enumerate([900, *frames] if frames else []):
        rows.append({'kind': 'start', 'tag': tag, 'pair': pair, 'first_frame': frame, 'graphics': 200, 'settings': 80})
    return rows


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

    def test_runs_at_different_window_sizes_tell_nothing(self):
        # As builds 75 and 71 were measured: two of ten windows weren't as asked.
        rows = measured('new', private=190, odd={2: (1418, 978)}) + measured('base', odd={1: (1120, 760)})
        failed, _, unsure = usage_report.gate(rows)
        self.assertEqual((failed, len(unsure)), ([], 1), 'not heavier: it may be the window')
        for words in ('1418x978 in new 2', '1120x760 in base 1', '1500x1000 in new 1, new 3'):
            self.assertIn(words, unsure[0])
        self.assertEqual(usage_report.sizes(measured('new') + measured('base')), [])
        hidden = [sample(100, process(), window=None)]
        self.assertIn('no window', usage_report.sizes(hidden)[0])

    def test_a_window_resized_during_a_run_is_seen(self):
        rows = measured('new') + measured('base')
        rows[-1]['window'] = SIZE | {'width': 1400}
        self.assertEqual(len(usage_report.sizes(rows)), 1)

    def test_twelve_megabytes_more_fail_and_two_do_not(self):
        base = measured('base')
        failed, _, unsure = usage_report.gate(measured('new', private=182) + base)
        self.assertEqual((len(failed), unsure), (1, []))
        self.assertEqual(usage_report.gate(measured('new', private=172) + base), ([], [], []))

    def test_a_like_build_is_no_slower_though_one_start_is(self):
        self.assertEqual(usage_report.slower(STARTS, STARTS), ([], [], []))
        self.assertEqual(usage_report.slower([*STARTS[:14], 900], STARTS), ([], [], []), 'one far off')
        self.assertEqual(usage_report.slower([at - 60 for at in STARTS], STARTS), ([], [], []), 'faster')

    def test_fifty_milliseconds_more_to_the_first_frame_fail(self):
        failed, _, unsure = usage_report.slower([at + 50 for at in STARTS], STARTS)
        self.assertEqual((failed, unsure), (['first_frame: 315 ms, was 265 ms, at most 290 ms'], []))
        self.assertEqual(len(usage_report.slower([at + 30 for at in STARTS], STARTS)[0]), 1)
        self.assertEqual(usage_report.slower([at + 20 for at in STARTS], STARTS)[0], [])

    def test_starts_that_tell_nothing(self):
        wild = [200, 260, 320, 380, 440, 500, 560, 620, 680]
        for new, base in ((STARTS[:8], STARTS), (STARTS, STARTS[:8]), (STARTS, [None] * 15), (STARTS, [*STARTS, None]),
                          ([at + 500 for at in wild], wild)):
            failed, _, unsure = usage_report.slower(new, base)
            self.assertEqual((failed, len(unsure)), ([], 1), base)

    def test_the_first_start_of_each_build_is_left_out(self):
        rows = measured('new', frames=STARTS) + measured('base', frames=STARTS)
        self.assertEqual(usage_report.first_frames(rows)['new'], STARTS)
        self.assertEqual(usage_report.first_frames(list(reversed(rows)))['base'], STARTS, 'by number, not by place')

    def test_the_gate_judges_what_was_measured(self):
        slow = [at + 50 for at in STARTS]
        base = measured('base', frames=STARTS)
        self.assertEqual(usage_report.gate(measured('new', frames=STARTS) + base), ([], [], []))
        self.assertEqual(len(usage_report.gate(measured('new', private=190, frames=slow) + base)[0]), 2)
        self.assertEqual(usage_report.gate(measured('new') + measured('base')), ([], [], []), 'no starts asked for')

    def test_measured_again_only_what_failed_counts(self):
        slow = [at + 50 for at in STARTS]
        rows = measured('new', private=190, frames=slow) + measured('base', frames=STARTS)
        self.assertEqual([line.split(':')[0] for line in usage_report.gate(rows, ['private'])[0]], ['private'])
        starts = [row for row in rows if row['kind'] != 'sample']
        failed, _, unsure = usage_report.gate(starts, ['first_frame'])
        self.assertEqual((len(failed), unsure), (1, []), 'with no run of the pairs')
        self.assertEqual(len(usage_report.gate(measured('new') + measured('base'), ['first_frame'])[2]), 1, 'no starts')

    def test_an_older_build_only_warns_at_twice_the_margin(self):
        rows = measured('new', private=180, frames=STARTS) + measured('base', private=178, frames=STARTS)
        self.assertEqual(usage_report.gate(rows + measured('fixed', private=171, frames=STARTS)), ([], [], []), 'under twice')
        older = measured('fixed', private=160, frames=[at - 60 for at in STARTS])
        failed, warned, unsure = usage_report.gate(rows + older)
        self.assertEqual((failed, len(warned), unsure), ([], 2, []))
        self.assertTrue(all(line.startswith('against the older build, ') for line in warned), warned)
        failed, warned, unsure = usage_report.gate(rows + measured('fixed', private=171, frames=[None] * 15))
        self.assertEqual((failed, len(warned), unsure), ([], 1, []), "what it can't tell stops nothing")

    def test_a_weak_pc_is_shown_beside_this_one(self):
        rows = measured('free', private=170, frames=[400, 410, 420]) + measured('cores', private=175, frames=[800, 820, 840])
        lines, whole = usage_report.weak(rows + measured('weak', private=300, frames=[900, 950, 1000]))
        said = '\n'.join(lines)
        self.assertTrue(whole, said)
        self.assertRegex(said, r'First frame +410 ms +820 ms +950 ms')
        self.assertRegex(said, r'Settings read +80 ms +80 ms +80 ms')
        self.assertRegex(said, r"Task Manager's memory +170 MB +175 MB +300 MB")
        self.assertEqual([line for line in lines if line.startswith('OVER')],
                         ["OVER: Task Manager's memory, the same, no card: 300 MB, to stay under 250 MB"])
        self.assertIn("aren't in it", lines[-1])

    def test_a_weak_pc_over_one_percent_of_a_core_is_told(self):
        rows = measured('free') + measured('cores') + measured('weak')
        for row in rows:
            if row['kind'] == 'sample' and row['tag'] == 'weak' and row['t'] == 105:
                row['processes'][0]['cpu'] = 0.1
        lines, whole = usage_report.weak(rows)
        self.assertTrue(whole)
        self.assertIn('OVER: Processor, of one core, the same, no card: 2.00%, to stay under 1.00%', lines)
        self.assertIn('First frame: not measured.', lines)

    def test_a_weak_pc_with_something_missing_says_so(self):
        whole = measured('free', frames=[400] * 3) + measured('cores', frames=[None] * 3) + measured('weak', frames=[900] * 3)
        lines, told = usage_report.weak(whole)
        self.assertFalse(told)
        self.assertIn("CAN'T TELL: First frame: not told in every run, few slow cores", lines)
        self.assertFalse(usage_report.weak(measured('free') + measured('cores'))[1], 'one way never ran')
        self.assertFalse(usage_report.weak(measured('free') + measured('cores') + measured('weak', odd={1: (1120, 760)}))[1])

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
