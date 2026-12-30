#!/usr/bin/env python3
"""Read the samples scripts/compare-clients.ps1 took on Windows.

  usage_report.py FILE...            two clients side by side, and how each grew
  usage_report.py --gate FILE        whether the new build is heavier than the
                                     base one (scripts/check-weight.ps1)
  usage_report.py --states FILE      one build on this PC, on few slow cores and
                                     without a card (scripts/weak-pc.ps1)
  usage_report.py --bench NEW BASE   the same of two tables scripts/bench-discord
                                     printed, by what doesn't vary between runs

The gate exits with 1 when the new build is heavier or slower to its first
frame, and with 2 when it can't tell: a sample is missing, the windows weren't
all of one size, or the base build differs from itself by more than the margin.
--only NAMES judges those numbers alone, as when a failure is measured again.
Runs of a third build, tagged "fixed", an older one, only warn, at twice the
margin.
"""
import argparse
import json
from pathlib import Path
from statistics import median
import sys

MIB = 1 << 20
HOUR = 3600
# How much more the new build may take: this many, or this share of the base,
# whichever is more; and whether more than that fails or only warns.
MARGINS = {
    'private': (5 * MIB, 0.03, True),
    'gpu_memory': (4 * MIB, 0.0, True),
    'threads': (4, 0.0, True),
    'handles': (0, 0.15, False),
    'exe_bytes': (0, 0.02, False),
}
# The same for the milliseconds to the first frame. From eight real starts (256
# 258 262 265 265 275 287 342): of 15 starts each, a like build fails this once in
# two thousand, and one 30 ms slower six times in seven.
FIRST_FRAME = (25, 0.0, True)
# Starts of each build, without its first, under which nothing is said.
STARTS = 9
# The ways scripts/weak-pc.ps1 starts a build, and what a build at rest should
# stay under: the targets of docs/measurements/README.md.
STATES = {'free': 'this PC as it is', 'cores': 'few slow cores', 'weak': 'the same, no card'}
CEILINGS = {'private_working': 250 * MIB, 'cpu_percent': 1.0}
# Points a growth's slope is worked out from at most: each is compared with
# every other.
POINTS = 400


def load(paths):
    """The rows of the files, in order. A line cut short by a crash is left out."""
    rows = []
    for path in paths:
        for line in Path(path).read_text(encoding='utf-8-sig').splitlines():
            try:
                rows.append(json.loads(line))
            except ValueError:
                print(f'left out a line of {path} that is no JSON', file=sys.stderr)
    return rows


def key(process):
    """A process: Windows gives an ended one's id to another."""
    return process['pid'], process['born']


def life(sample):
    """The start of the client's first process: another after a restart."""
    return min(process['born'] for process in sample['processes'])


def place(sample):
    window = sample['window']
    if window is None:
        return 'no window'
    if window['minimized']:
        return 'minimized'
    return 'in front' if window['front'] else 'behind'


def summed(sample, name):
    """A number over the client's processes; none where Windows didn't tell one."""
    values = [process[name] for process in sample['processes']]
    return None if None in values else sum(values)


def spent(before, after, read):
    """What the client's processes used up between two samples, by `read`.

    One that began in between counts from nothing. What one that ended used
    after its last sample isn't known, and is left out.
    """
    was = {key(process): read(process) for process in before['processes']}
    total = {}
    for process in after['processes']:
        old = was.get(key(process))
        if old is None:
            if process['born'] < before['t'] - 1:
                continue
            old = {}
        for name, value in read(process).items():
            total[name] = total.get(name, 0) + max(0, value - old.get(name, 0))
    return total


def cpu(process):
    return {'cpu': process['cpu']}


def engines(process):
    """Seconds by the kind of engine, as Task Manager's column takes them."""
    kinds = {}
    for name, seconds in process['gpu'].items():
        kind = name.split('/', 1)[0]
        kinds[kind] = kinds.get(kind, 0) + seconds
    return kinds


def middle(values):
    values = [value for value in values if value is not None]
    return median(values) if values else None


def totals(samples, every=5):
    """One client's numbers over `samples`, all in one state, in order."""
    seconds, cpu_seconds, gpu = 0, 0, {}
    for before, after in zip(samples, samples[1:]):
        took = after['t'] - before['t']
        # Not across a sleep, a restart or a time in another place.
        if not 0 < took <= every * 3 or place(before) != place(after) or life(before) != life(after):
            continue
        seconds += took
        cpu_seconds += spent(before, after, cpu)['cpu'] if after['processes'] else 0
        for kind, used in spent(before, after, engines).items():
            gpu[kind] = gpu.get(kind, 0) + used
    result = {
        'samples': len(samples),
        'seconds': seconds,
        'cpu_seconds': cpu_seconds if seconds else None,
        'cpu_percent': cpu_seconds / seconds * 100 if seconds else None,
        'gpu_percent': max(gpu.values(), default=0) / seconds * 100 if seconds else None,
        'private_peak': max(summed(sample, 'private') for sample in samples),
        'processes': middle([len(sample['processes']) for sample in samples]),
        'gpu_memory': middle([summed(sample, 'gpu_dedicated') for sample in samples]),
        'gpu_shared': middle([summed(sample, 'gpu_shared') for sample in samples]),
    }
    for name in ('private', 'private_working', 'working', 'handles', 'threads'):
        result[name] = middle([summed(sample, name) for sample in samples])
    return result


def growth(samples, where, settle=HOUR):
    """How much one client's private memory and handles grow an hour in one place.

    Only over its longest life, after its first hour there: a step as the
    window comes to the front isn't growth. The middle of the slopes between
    every two samples, which a few odd ones don't move. None under an hour.
    """
    lives = {}
    for sample in samples:
        lives.setdefault(life(sample), []).append(sample)
    longest = max(lives.values(), key=len, default=[])
    kept = [sample for sample in longest if place(sample) == where and sample['t'] - life(sample) >= settle]
    if not kept or kept[-1]['t'] - kept[0]['t'] < HOUR:
        return None
    step = max(1, -(-len(kept) // POINTS))
    kept = kept[::step]
    result = {'hours': (kept[-1]['t'] - kept[0]['t']) / HOUR}
    for name in ('private', 'handles'):
        points = [(sample['t'], summed(sample, name)) for sample in kept]
        result[name] = median(
            (later - value) / (then - at) * HOUR
            for index, (at, value) in enumerate(points)
            for then, later in points[index + 1:]
            if then > at
        )
    return result


def alike(ours, theirs):
    """Why two clients' samples can't be compared; empty when they can."""
    reasons = []
    for name, samples in (('A', ours), ('B', theirs)):
        if not samples:
            reasons.append(f'{name} has no sample there')
    if reasons:
        return reasons
    for side in ('width', 'height'):
        sizes = [middle([sample['window'][side] for sample in samples if sample['window']]) for samples in (ours, theirs)]
        if None not in sizes and abs(sizes[0] - sizes[1]) > 0.02 * max(sizes):
            reasons.append(f"the windows' {side}s differ: {sizes[0]:.0f} and {sizes[1]:.0f}")
    lengths = [len(samples) for samples in (ours, theirs)]
    if max(lengths) > 2 * min(lengths):
        reasons.append(f'one was sampled over twice as often there: {lengths[0]} and {lengths[1]}')
    return reasons


def allowed(base, margin):
    least, share, _ = margin
    return base + max(least, base * share)


def runs(rows):
    """Each run's numbers by build, then by pair: {'new': {1: {...}}, 'base': ...}."""
    samples, sizes = {}, {}
    for row in rows:
        if row['kind'] == 'build':
            sizes[row['tag']] = row['bytes']
        elif row['kind'] == 'sample':
            samples.setdefault((row['tag'], row['pair']), []).append(row)
    result = {'new': {}, 'base': {}}
    for (tag, pair), kept in samples.items():
        result.setdefault(tag, {})[pair] = totals(kept) | ({'exe_bytes': sizes[tag]} if tag in sizes else {})
    return result


def verdict(new, base, margins=None):
    """What the new build takes more of than its margin, what only warns, and
    what can't be told, as three lists of words. `new` and `base` are the runs'
    numbers, one dict a run."""
    failed, warned, unsure = [], [], []
    if len(new) < 3 or len(base) < 3:
        return failed, warned, [f'{len(new)} runs of the new build and {len(base)} of the base: 3 of each at least']
    for name, margin in (margins or MARGINS).items():
        ours = [run[name] for run in new if run.get(name) is not None]
        theirs = [run[name] for run in base if run.get(name) is not None]
        if len(ours) < len(new) or len(theirs) < len(base):
            unsure.append(f'{name}: not told in every run')
            continue
        was, now = median(theirs), median(ours)
        most, fails = allowed(was, margin), margin[2]
        words = f'{name}: {shown(name, now)}, was {shown(name, was)}, at most {shown(name, most)}'
        if fails and max(theirs) - min(theirs) > most - was:
            unsure.append(f'{name}: the base alone goes from {shown(name, min(theirs))} to {shown(name, max(theirs))}')
        elif now > most:
            (failed if fails else warned).append(words)
    return failed, warned, unsure


def sizes(rows):
    """What's wrong with the windows' sizes over all the runs, in words: a
    larger window takes more memory, whatever the build. Empty when all are one."""
    told = {}
    for row in rows:
        if row['kind'] == 'sample':
            window = row['window']
            size = f"{window['width']}x{window['height']}" if window else 'no window'
            told.setdefault(size, {})[f"{row['tag']} {row['pair']}"] = True
    if len(told) < 2 and 'no window' not in told:
        return []
    return ["the windows' sizes differ: " + '; '.join(f'{size} in {", ".join(those)}' for size, those in told.items())]


def first_frames(rows, name='first_frame'):
    """Each build's milliseconds to its first frame, or to another step, start
    by start, without its first start, which finds nothing warm. None where one
    wasn't told."""
    starts = {}
    for row in rows:
        if row['kind'] == 'start':
            starts.setdefault(row['tag'], []).append((row['pair'], row[name]))
    return {tag: [frame for _, frame in sorted(those, key=lambda one: one[0])[1:]] for tag, those in starts.items()}


def slower(new, base, margin=FIRST_FRAME):
    """As verdict, of the milliseconds to the first frame. By the middle start:
    one far slower than the others is usual, and says nothing of the build."""
    for tag, those in (('base', base), ('new', new)):
        told = [frame for frame in those if frame is not None]
        if len(told) < STARTS or len(told) < len(those):
            return [], [], [f'first_frame: {len(told)} starts of the {tag} build told, {STARTS} at least and all of them']
    was, now = median(base), median(new)
    most = allowed(was, margin)
    # How far from the middle half of the base's own starts are.
    apart = median(abs(frame - was) for frame in base)
    if apart > most - was:
        return [], [], [f"first_frame: half of the base's own starts are over {apart:.0f} ms from its middle"]
    if now > most:
        return [f'first_frame: {now:.0f} ms, was {was:.0f} ms, at most {most:.0f} ms'], [], []
    return [], [], []


def gate(rows, only=()):
    """As verdict, of all that check-weight.ps1 measured, or of `only` those
    numbers. The older build decides nothing: it only warns."""
    margins = {name: margin for name, margin in MARGINS.items() if not only or name in only}
    found, frames = runs(rows), first_frames(rows)
    odd = sizes(rows) if margins else []

    def against(tag, times):
        said = [], [], []
        if margins and not odd:
            wider = {name: (least * times, share * times, fails) for name, (least, share, fails) in margins.items()}
            for whole, part in zip(said, verdict(list(found['new'].values()), list(found.get(tag, {}).values()), wider)):
                whole.extend(part)
        if 'first_frame' in only or (frames and not only):
            least, share, fails = FIRST_FRAME
            for whole, part in zip(said, slower(frames.get('new', []), frames.get(tag, []), (least * times, share * times, fails))):
                whole.extend(part)
        return said

    failed, warned, unsure = against('base', 1)
    unsure = odd + unsure
    if 'fixed' in found or 'fixed' in frames:
        more, little, untold = against('fixed', 2)
        warned += [f'against the older build, {words}' for words in more + little]
        warned += [f"against the older build, can't tell: {words}" for words in untold]
    return failed, warned, unsure


def weak(rows):
    """What scripts/weak-pc.ps1 measured, in words, and what's missing of it."""
    found, missing = runs(rows), sizes(rows)
    timed = any(row['kind'] == 'start' for row in rows)
    lines = [f'{"the middle of the runs":<34}' + ''.join(f'{words:>20}' for words in STATES.values())]
    over = []
    for name, words in (('settings', 'Settings read'), ('first_frame', 'First frame'), ('cpu_percent', 'Processor, of one core'),
                        ('private_working', "Task Manager's memory"), ('private', 'Private memory'), ('gpu_memory', "Graphics card's memory")):
        start = name in ('settings', 'first_frame')
        if start and not timed:
            continue
        starts = first_frames(rows, name) if start else {}
        said = []
        for tag, state in STATES.items():
            values = starts.get(tag, []) if start else [run.get(name) for run in found.get(tag, {}).values()]
            if not values or None in values:
                missing.append(f'{words}: not told in every run, {state}')
                said.append('-')
                continue
            value = median(values)
            said.append(f'{value:.0f} ms' if start else shown(name, value))
            if value > CEILINGS.get(name, value):
                over.append(f'OVER: {words}, {state}: {shown(name, value)}, to stay under {shown(name, CEILINGS[name])}')
        lines.append(f'{words:<34}' + ''.join(f'{value:>20}' for value in said))
    if not timed:
        lines.append('First frame: not measured.')
    lines += over + [f"CAN'T TELL: {words}" for words in missing]
    return lines + ["On the preview alone: an account, calls and the network aren't in it, nor 8 GB of memory."], not missing


def table(text):
    """The rows of the first table scripts/bench-discord prints, by case."""
    rows, head = {}, None
    for line in text.splitlines():
        if not line.startswith('|'):
            continue
        cells = [cell.strip() for cell in line.strip().strip('|').split('|')]
        if cells[0] == 'case':
            head = cells
        elif head and len(cells) == len(head) and set(cells[0]) != {'-'}:
            rows[cells[0]] = dict(zip(head, cells))
    return rows


def bench(new, base):
    """What takes more than two tables' base: allocations over 2%, or any more
    renders of the open channel. Times vary too much between runs to say."""
    failed = []
    ours, theirs = table(new), table(base)
    if not theirs or set(theirs) - set(ours):
        return ['the tables have different cases']
    for case, was in theirs.items():
        now = ours[case]
        for column, share in (('allocations/op', 0.02), ('open channel renders', 0)):
            before, after = float(was[column]), float(now[column])
            if after > before * (1 + share):
                failed.append(f'{case}: {column} {after:g}, was {before:g}')
    return failed


def shown(name, value):
    if value is None:
        return '-'
    if name in ('private', 'private_peak', 'private_working', 'working', 'gpu_memory', 'gpu_shared', 'exe_bytes'):
        return f'{value / MIB:.0f} MB'
    if name.endswith('_percent'):
        return f'{value:.2f}%'
    if name.endswith('seconds'):
        return f'{value:.1f} s'
    return f'{value:.0f}'


LINES = [
    ('private', 'Private memory'), ('private_peak', 'Private memory, at most'),
    ('private_working', "Task Manager's memory"), ('working', 'Working set (shared pages count in each process)'),
    ('cpu_seconds', 'Processor time'), ('cpu_percent', 'Processor, of one core'),
    ('gpu_percent', "Graphics card's busiest engine"), ('gpu_memory', "Graphics card's memory"),
    ('gpu_shared', "Memory shared with the card"), ('handles', 'Handles'), ('threads', 'Threads'),
    ('processes', 'Processes'), ('seconds', 'Measured over'),
]


def report(rows):
    """The words for each state and place, one client beside the other."""
    lines, states = [], {}
    for row in rows:
        if row['kind'] == 'run':
            about = states.setdefault(row['state'], {'A': [], 'B': [], 'every': row['every'], 'names': row['names']})
            about['every'] = max(about['every'], row['every'])
            if row['other_version'] and f"B is version {row['other_version']}" not in lines:
                lines.append(f"B is version {row['other_version']}")
        elif row['kind'] == 'sample':
            states[row['state']][row['client']].append(row)
    for state, about in states.items():
        names = about['names']
        both = bool(names['B'])
        for where in ('in front', 'behind', 'minimized', 'no window'):
            sides = {name: [sample for sample in about[name] if place(sample) == where] for name in ('A', 'B')}
            if not sides['A'] and not sides['B']:
                continue
            lines += ['', f'{state}, {where}: A is {names["A"]}' + (f', B is {names["B"]}' if both else '')]
            numbers = {name: totals(samples, about['every']) if samples else {} for name, samples in sides.items()}
            for name, words in LINES:
                values = [shown(name, numbers[side].get(name)) for side in ('AB' if both else 'A')]
                lines.append(f'  {words:<50}' + ''.join(f'{value:>12}' for value in values))
            if both:
                lines += [f'  NOT ALIKE, so not to be compared: {reason}' for reason in alike(sides['A'], sides['B'])]
            for name in ('A', 'B'):
                grew = growth(about[name], where)
                if grew:
                    lines.append(f"  {name} grew {grew['private'] / MIB:+.2f} MB and {grew['handles']:+.1f} handles an hour, over {grew['hours']:.1f} hours")
        for name in ('A', 'B') if both else ('A',):
            samples = about[name]
            counted = sorted({process['name'] for sample in samples for process in sample['processes']})
            lines.append(f'  Processes counted as {name}: {", ".join(counted) or "none"}')
            unread = max((sample['unread'] for sample in samples), default=0)
            if unread:
                lines.append(f"  Windows didn't tell of {unread} of {name}'s processes: its numbers are too low")
            if len({life(sample) for sample in samples}) > 1:
                lines.append(f'  {name} was started again in between')
    return lines + ['', 'Network: not measured.']


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('files', nargs='+')
    how = parser.add_mutually_exclusive_group()
    how.add_argument('--gate', action='store_true')
    how.add_argument('--bench', action='store_true')
    how.add_argument('--states', action='store_true')
    parser.add_argument('--only', default='', help='the numbers the gate judges, apart by commas')
    args = parser.parse_args()
    if args.bench:
        if len(args.files) != 2:
            parser.error('--bench takes the new table and the base one')
        failed = bench(*(Path(path).read_text(encoding='utf-8') for path in args.files))
        print('\n'.join(['HEAVIER', *failed] if failed else ['Not heavier.']))
        return 1 if failed else 0
    rows = load(args.files)
    if args.states:
        lines, whole = weak(rows)
        print('\n'.join(lines))
        return 0 if whole else 2
    if not args.gate:
        print('\n'.join(report(rows)).strip())
        return 0
    only = [name for name in args.only.split(',') if name]
    unknown = set(only) - set(MARGINS) - {'first_frame'}
    if unknown:
        parser.error(f'--only knows no {", ".join(sorted(unknown))}')
    found, frames = runs(rows), first_frames(rows)
    for name in ('private', 'gpu_memory', 'threads', 'handles', 'cpu_percent', 'gpu_percent', 'working', 'exe_bytes'):
        for tag, those in found.items():
            if those:
                print(f'{name:<12}{tag:<6}' + ''.join(f'{shown(name, run.get(name)):>10}' for run in those.values()))
    for tag, those in frames.items():
        print(f'{"first_frame":<12}{tag:<6}' + ''.join(f'{"-" if frame is None else f"{frame:.0f}":>5}' for frame in those) + ' ms')
    failed, warned, unsure = gate(rows, only)
    for title, words in (('HEAVIER', failed), ('Warning', warned), ("CAN'T TELL", unsure)):
        for line in words:
            print(f'{"SLOWER" if title == "HEAVIER" and line.startswith("first_frame") else title}: {line}')
    if not frames and not only:
        print('First frame: not measured.')
    print("On the preview alone: calls and the network aren't in it.")
    if failed:
        return 1
    if unsure:
        return 2
    print('Not heavier, nor slower.' if frames else 'Not heavier.')
    return 0


if __name__ == '__main__':
    sys.exit(main())
