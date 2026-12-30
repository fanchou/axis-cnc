"""Real native fit and paired shadow comparison, separate from the 11 regressions."""
import sys
from pathlib import Path

from .candidates import require
from .experiment import run, write_new, load_run
from .fixture import fixture
from .policy import fit, compare
from .replay import digest, encode


def experiment(lib, out):
    def trial(label, width, length, shoulder=False, policy=None):
        source, recipes = fixture(lib, width, length, shoulder, rough=True)
        config = dict(project=digest(source), frame='AXIS_FINAL_MM', budget=2, timeout_s=180,
                      split='holdout' if shoulder else 'train', probes=None, recipes=recipes,
                      family='shoulder' if shoulder else 'slot')
        result = run(lib, source, config, out / label, policy=policy)
        write_new(out / label / 'parent.axis', source)
        show = dict(decision=result['decision'], ranking=result['ranking'],
                    trials=[(t['planner'], t['verdict'], t.get('reasons')) for t in result['trials']],
                    base=result.get('base'), reason=result.get('reason'), cycle_s=result.get('cycle_s'))
        print('HL-TRIAL', label, encode(show).decode(), flush=True)
        require(result == load_run(out / label), 'run persistence')
        return result

    train = [trial('slot-a', 20, 12), trial('slot-b', 24, 16)]
    policy = fit(train)
    write_new(out / 'candidate-policy.json', policy)
    a = trial('baseline', 14, 12, True)
    b = trial('shadow', 14, 12, True, policy)
    result = compare([(a, b)])
    require((out / 'baseline/review.axis').read_bytes() == (out / 'shadow/review.axis').read_bytes(),
            'the learned order must preserve this fixture’s selected project')
    print('HL-COMPARE', result, len(a['trials']), len(b['trials']), flush=True)
    require(result == 'REVIEW', 'expected fewer whole candidate attempts with equal cycle')


if __name__ == '__main__':
    experiment(sys.argv[1], Path(sys.argv[2]))
