"""Usage: python3 -m cad.advanced.hl --help"""
import argparse
from pathlib import Path

from .experiment import feedback, load_run, read, run, write_new
from .policy import compare, fit
from .replay import digest, isolated


def main():
    parser = argparse.ArgumentParser(description='AXIS offline rest experiments')
    subs = parser.add_subparsers(dest='action', required=True)
    prepare = subs.add_parser('prepare', help='canonicalize a project to a new file')
    prepare.add_argument('lib')
    prepare.add_argument('project')
    prepare.add_argument('output')
    trial = subs.add_parser('run')
    trial.add_argument('lib')
    trial.add_argument('project')
    trial.add_argument('manifest')
    trial.add_argument('out')
    trial.add_argument('--policy')
    trial.add_argument('--probes')
    learn = subs.add_parser('learn')
    learn.add_argument('output')
    learn.add_argument('runs', nargs='+')
    test = subs.add_parser('compare')
    test.add_argument('--pair', nargs=2, action='append', required=True, metavar=('BASE', 'SHADOW'))
    review = subs.add_parser('review')
    review.add_argument('run')
    review.add_argument('choice', choices=['accept', 'reject', 'revise'])
    review.add_argument('reason')
    args = parser.parse_args()
    if args.action == 'prepare':
        raw = read(args.project)
        src = isolated(args.lib, 'import', 300, **{
            k: raw[k] for k in ('code', 'setup', 'geometry')})['data']
        write_new(args.output, src)
        print(digest(src))
    elif args.action == 'run':
        record = run(args.lib, read(args.project), read(args.manifest), Path(args.out),
                     policy=read(args.policy) if args.policy else None,
                     probes=read(args.probes) if args.probes else None)
        print(record['decision'], record.get('reason', ''), len(record['trials']), args.out)
        if not record['complete']:
            raise SystemExit(2)
    elif args.action == 'learn':
        policy = fit(map(load_run, args.runs))
        write_new(args.output, policy)
        print(digest(policy), len(policy['rules']))
    elif args.action == 'compare':
        status = compare((load_run(a), load_run(b)) for a, b in args.pair)
        print(status)
        if status != 'REVIEW':
            raise SystemExit(1)
    else:
        feedback(args.run, args.choice, args.reason)


if __name__ == '__main__':
    main()
