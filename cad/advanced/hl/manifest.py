"""Immutable host inputs. A recipe is authorized only for its exact project."""
import base64
import hashlib
from pathlib import Path

from .candidates import catalog, number, require
from .evidence import REV
from .replay import digest, file_hash


def validate_probes(source, probes, expected):
    stl = source['geometry']['stl']
    require(isinstance(stl, str) and stl, 'missing STL')
    mesh = hashlib.sha256(base64.b64decode(stl, validate=True)).hexdigest()
    if probes is not None:
        require(probes['mesh'] == mesh and expected == digest(probes)
                and len(probes['step']) == 64 and probes['unprobed_faces'] == 0
                and 0 < len(probes['rows']) <= 4096
                and all(len(row) == 7 for row in probes['rows']), 'probe identity or coverage')
    else:
        require(expected is None, 'required probe set missing')
    return mesh


def freeze(lib, source, config, probes=None):
    require(set(source) == {'setup', 'geometry', 'code'}, 'project fields')
    require(set(config) == {'project', 'family', 'split', 'budget', 'timeout_s',
                            'recipes', 'probes', 'frame'}, 'manifest fields')
    require(config['project'] == digest(source), 'project changed')
    require(isinstance(config['family'], str) and config['family'].strip() and
            config['split'] in ('train', 'holdout', 'shadow', 'regression'), 'family or split')
    require(config['frame'] == 'AXIS_FINAL_MM', 'frame')
    require(type(config['budget']) is int and 1 <= config['budget'] <= 32 and
            number(config['timeout_s'], 1, 7200), 'limits')
    mesh = validate_probes(source, probes, config['probes'])
    recipes = catalog(source, config['recipes'])
    engine = file_hash(Path(lib))
    snapshot = digest([REV, engine, config])
    return dict(engine=engine, audit=REV, snapshot=snapshot, mesh=mesh,
                family=config['family'], split=config['split'], project=config['project'],
                budget=config['budget'], timeout_s=config['timeout_s']), recipes
