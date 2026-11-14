"""Conservative structural change gate, not a proof of semantic API compatibility."""
import argparse
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def changes(old, new, direction, pointer=''):
    issues = []
    for key in ['type', 'format', 'const', 'pattern']:
        if old.get(key) != new.get(key):
            issues.append(f'{pointer}: changed {key}')
    before, after = set(old.get('required', [])), set(new.get('required', []))
    if direction == 'request' and after - before:
        issues.append(f'{pointer}: added required input fields {sorted(after-before)}')
    if direction != 'request' and before - after:
        issues.append(f'{pointer}: removed required output fields {sorted(before-after)}')
    if 'enum' in old or 'enum' in new:
        left = set(map(json.dumps, old.get('enum', [])))
        right = set(map(json.dumps, new.get('enum', [])))
        input_narrowed = direction == 'request' and 'enum' in new and ('enum' not in old or not left.issubset(right))
        output_widened = direction != 'request' and 'enum' in old and ('enum' not in new or not right.issubset(left))
        if input_narrowed or output_widened:
            issues.append(f'{pointer}: incompatible enum change')
    for key in ['minimum','maximum','minLength','maxLength','minItems','maxItems','additionalProperties','uniqueItems']:
        if old.get(key) != new.get(key):
            issues.append(f'{pointer}: changed constraint {key}; review/version required')
    old_props, new_props = old.get('properties',{}), new.get('properties',{})
    if direction != 'request' and old.get('additionalProperties') is False and new_props.keys() - old_props.keys():
        issues.append(f'{pointer}: output adds properties rejected by old closed consumer schema')
    for name, schema in old_props.items():
        if name not in new_props:
            issues.append(f'{pointer}/{name}: field removed')
        else:
            issues += changes(schema,new_props[name],direction,pointer+'/'+name)
    for key in ['items','anyOf','oneOf','allOf','if','then','not']:
        left, right = old.get(key), new.get(key)
        if isinstance(left,dict) and isinstance(right,dict):
            issues += changes(left,right,direction,pointer+'/'+key)
        elif left != right and (left is not None or right is not None):
            issues.append(f'{pointer}: changed {key}; review/version required')
    return issues


def previous(base, path):
    result = subprocess.run(['git','show',f'{base}:{path}'],cwd=ROOT,capture_output=True,text=True)
    return json.loads(result.stdout) if result.returncode == 0 else None


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--base',required=True)
    args = parser.parse_args()
    subprocess.run(['git','rev-parse','--verify',args.base+'^{commit}'],cwd=ROOT,check=True,stdout=subprocess.DEVNULL)
    issues = []
    compared = 0
    old_files = subprocess.check_output(['git','ls-tree','-r','--name-only',args.base,'--','contracts/schemas'],cwd=ROOT,text=True).splitlines()
    for filename in old_files:
        if not filename.endswith('.json'):
            continue
        old = previous(args.base,filename)
        path = ROOT/filename
        compared += 1
        if not path.exists():
            issues.append(filename+': versioned schema removed')
            continue
        new = json.loads(path.read_text())
        if old.get('$id') != new.get('$id'):
            issues.append(filename+': schema identity changed in place; keep old version')
        direction = 'request' if '/request/' in filename else 'response'
        for item in changes(old,new,direction):
            issues.append(filename+item)
        for name, schema in old.get('$defs',{}).items():
            if name not in new.get('$defs',{}):
                issues.append(filename+'#/$defs/'+name+': flow schema removed')
            else:
                issues += [filename+'#/$defs/'+name+item for item in changes(schema,new['$defs'][name],direction)]
    old_registry = previous(args.base,'architecture/flows/flow-registry.yaml')
    if old_registry:
        new_flows = {flow['flow_id']:flow for flow in json.loads((ROOT/'architecture/flows/flow-registry.yaml').read_text())['flows']}
        for flow in old_registry['flows']:
            current = new_flows.get(flow['flow_id'])
            if current is None:
                issues.append(flow['flow_id']+': flow removed')
            elif any(flow[key]!=current[key] for key in ['http','schema_in','schema_out','authorization','data_owner']):
                issues.append(flow['flow_id']+': boundary/ownership/security changed; create explicit versioned migration')
    if issues:
        print('\n'.join(issues),file=sys.stderr)
        return 1
    if compared:
        print(f'No flagged structural breaking changes in {compared} existing schema files against {args.base}. Business semantics still require review.')
    else:
        print(f'Bootstrap: {args.base} contains no contract schemas. No backwards-compatibility claim can be made yet.')
    return 0


if __name__ == '__main__':
    sys.exit(main())
