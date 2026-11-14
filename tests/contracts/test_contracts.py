"""Contract artifact checks only. No app import, network requests or DB writes."""
import copy
import importlib.util
import json
from pathlib import Path
import subprocess
import unittest
from urllib.parse import unquote

import yaml
from jsonschema import Draft202012Validator, FormatChecker

ROOT = Path(__file__).resolve().parents[2]


def read(path):
    return yaml.safe_load((ROOT / path).read_text())


def resolve(ref, base=None):
    file, _, fragment = ref.partition('#')
    path = (base.parent / file if base and file else ROOT / file) if file else base
    value = yaml.safe_load(path.read_text())
    for token in fragment.lstrip('/').split('/') if fragment else []:
        value = value[unquote(token).replace('~1', '/').replace('~0', '~')]
    return value


def validator(ref):
    return Draft202012Validator(resolve(ref), format_checker=FormatChecker())


class Contracts(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.flows = read('architecture/flows/flow-registry.yaml')['flows']
        cls.cases = read('tests/contracts/examples.json')['cases']

    def test_all_documents_parse_and_local_refs_resolve(self):
        files = list((ROOT / 'contracts').rglob('*.json')) + list((ROOT / 'contracts').rglob('*.yaml'))
        files += list((ROOT / 'architecture').rglob('*.yaml'))
        def check(node, base):
            if isinstance(node, dict):
                if '$ref' in node:
                    ref = node['$ref']
                    self.assertNotIn('://', ref, 'Keep schema references local for offline checks')
                    resolve(ref, base)
                for value in node.values():
                    check(value, base)
            elif isinstance(node, list):
                for value in node:
                    check(value, base)
        for path in files:
            with self.subTest(file=str(path.relative_to(ROOT))):
                check(yaml.safe_load(path.read_text()), path)

    def test_schema_metaschemas(self):
        for path in (ROOT / 'contracts/schemas').rglob('*.json'):
            schema = json.loads(path.read_text())
            Draft202012Validator.check_schema(schema)
            for value in schema.get('$defs', {}).values():
                Draft202012Validator.check_schema(value)

    def test_flow_completeness(self):
        required = {'flow_id','module','function','trigger','start_location','end_location','transport','schema_in','schema_out','required_fields','validation_rules','data_owner','persistence_target','side_effects','error_contract','authorization','version','trace_id','retry_policy','test_reference'}
        ids = [flow['flow_id'] for flow in self.flows]
        self.assertEqual(len(ids), len(set(ids)))
        for path in ['architecture/flows/flow-registry.yaml','architecture/flows/current-flow-registry.yaml','architecture/flows/current-external-boundaries.yaml']:
            for flow in read(path)['flows']:
                with self.subTest(flow=flow['flow_id']):
                    self.assertFalse(required - flow.keys())
                    self.assertIn(flow['status'], ['PROPOSED','SOURCE_OBSERVED'])
        for flow in self.flows:
            self.assertFalse(flow['runtime_enforced'])
            resolve(flow['schema_in'])
            resolve(flow['schema_out'])

    def test_all_flow_examples_and_required_fields(self):
        examples = {(case.get('flow_id'), case['id'].split('-')[-1]):case for case in self.cases if 'flow_id' in case}
        mutations = 0
        for flow in self.flows:
            for direction, kind in [('in','request'),('out','response')]:
                case = examples[(flow['flow_id'], kind)]
                check = validator(flow['schema_'+direction])
                with self.subTest(flow=flow['flow_id'], kind=kind):
                    check.validate(case['instance'])
                def delete_required(schema, instance, pointer=''):
                    nonlocal mutations
                    if not isinstance(instance, dict):
                        return
                    for key in schema.get('required', []):
                        invalid = copy.deepcopy(instance)
                        del invalid[key]
                        with self.subTest(flow=flow['flow_id'], kind=kind, missing=pointer+'/'+key):
                            self.assertFalse(Draft202012Validator(schema, format_checker=FormatChecker()).is_valid(invalid))
                        mutations += 1
                    for key, value in schema.get('properties', {}).items():
                        if key in instance:
                            delete_required(value, instance[key], pointer+'/'+key)
                delete_required(resolve(flow['schema_'+direction]), case['instance'])
        self.assertGreater(mutations, 200)

    def test_event_and_error_examples(self):
        for case in self.cases:
            if 'flow_id' not in case:
                with self.subTest(case=case['id']):
                    validator(case['schema']).validate(case['instance'])
        event = next(case for case in self.cases if case['id'] == 'UserCreated-event')
        for field in ['id','source','type','specversion']:
            invalid = copy.deepcopy(event['instance'])
            del invalid[field]
            self.assertFalse(validator(event['schema']).is_valid(invalid))

    def test_playback_formats_and_no_client_subject(self):
        case = next(case for case in self.cases if case['id'] == 'PLAY-01-request')
        for field, value in [('episodeId','not-uuid'),('deviceId',''),('preferredQuality','8k'),('userId','forged-subject')]:
            invalid = copy.deepcopy(case['instance'])
            invalid['body'][field] = value
            self.assertFalse(validator(case['schema']).is_valid(invalid), field)
        response = next(case for case in self.cases if case['id'] == 'PLAY-01-response')
        for field, value in [('sessionId','not-uuid'),('manifestUrl','javascript:alert(1)'),('expiresAt','tomorrow'),('availableQualities',['720p','720p'])]:
            invalid = copy.deepcopy(response['instance'])
            invalid[field] = value
            self.assertFalse(validator(response['schema']).is_valid(invalid), field)

    def test_web_cookie_does_not_leak_bearer_token(self):
        check = validator('contracts/schemas/response/platform.v1.json#/$defs/ID-02')
        value = copy.deepcopy(next(case['instance'] for case in self.cases if case['id']=='ID-02-response'))
        value['authentication'] = {'transport':'cookie', 'accessToken':'x'*30}
        self.assertFalse(check.is_valid(value))
        value['authentication'] = {'transport':'bearer'}
        self.assertFalse(check.is_valid(value))
        value['authentication']['accessToken'] = 'x'*30
        self.assertTrue(check.is_valid(value))

    def test_analytics_typed_whitelist(self):
        case = next(case for case in self.cases if case['id']=='AN-01-request')
        for properties in [{}, {'page':'https://secret.example/path?token=secret'}, {'page':'/movies','token':'secret'}, {'episodeId':'not-uuid'}]:
            invalid = copy.deepcopy(case['instance'])
            invalid['body']['properties'] = properties
            self.assertFalse(validator(case['schema']).is_valid(invalid))

    def test_current_route_and_model_inventory(self):
        subprocess.run(['node','scripts/inspect-contract-source.cjs','--check'], cwd=ROOT, check=True)
        current = read('architecture/flows/current-source.json')
        flows = read('architecture/flows/current-flow-registry.yaml')['flows']
        routes = {row['route_id']:row for row in current['routes']}
        self.assertEqual(set(routes), {flow['flow_id'] for flow in flows if 'route' in flow})
        for flow in flows:
            if 'route' in flow:
                row = routes[flow['flow_id']]
                self.assertEqual(flow['route']['effective_paths'],row['effective_paths'])
                function = flow['function']
                if '#' in function:
                    self.assertIn(function, current['function_contracts'])
        self.assertEqual(len(current['proxies']), len([flow for flow in flows if flow['flow_id'].startswith('CURRENT-PROXY-')]))
        edges = read('architecture/flows/current-external-boundaries.yaml')['flows']
        self.assertEqual(len(edges),len(current['client_boundaries'])+len(current['provider_boundaries']))
        self.assertEqual(len(edges),len({edge['flow_id'] for edge in edges}))

    def test_openapi_inventory_and_spec(self):
        from openapi_spec_validator import validate
        operations = {}
        for path in (ROOT / 'contracts/http').glob('*.yaml'):
            doc = yaml.safe_load(path.read_text())
            validate(doc, base_uri=path.as_uri())
            for endpoint, item in doc['paths'].items():
                for method, operation in item.items():
                    flow_id = operation['x-flow-id']
                    self.assertNotIn(flow_id, operations)
                    operations[flow_id] = (method,endpoint)
        self.assertEqual(operations, {flow['flow_id']:(flow['http']['method'],flow['http']['path']) for flow in self.flows if flow['http']})

    def test_every_schema_field_has_lineage(self):
        fields = read('architecture/flows/field-lineage.yaml')['fields']
        seen = set()
        for field in fields:
            key = (field['flow_id'],field['direction'],field['field'])
            self.assertNotIn(key,seen)
            seen.add(key)
            resolve(field['schema'])
            self.assertTrue(field['owner'])
            self.assertTrue(field['persistence'])
        expected = set()
        def visit(flow, direction, schema, pointer=''):
            for key, value in schema.get('properties', {}).items():
                current = pointer+'/'+key
                if not (pointer=='' and key in ['headers','path','query','body'] and flow['http'] and direction=='in'):
                    expected.add((flow['flow_id'],direction,current))
                visit(flow,direction,value,current)
            if 'items' in schema:
                visit(flow,direction,schema['items'],pointer+'/*')
        for flow in self.flows:
            for direction in ['in','out']:
                visit(flow,direction,resolve(flow['schema_'+direction]))
        self.assertEqual(seen,expected)
        contexts = read('architecture/flows/field-lineage.yaml')['context_fields']
        self.assertEqual({field['field'] for field in contexts},{'subjectId','sessionId','scopes','requestId'})
        for field in contexts:
            resolve(field['schema'])

    def test_asyncapi_event_inventory(self):
        doc = read('contracts/events/platform.asyncapi.yaml')
        self.assertEqual(doc['asyncapi'],'3.0.0')
        names = {path.name.replace('.v1.json','') for path in (ROOT/'contracts/schemas/events').glob('*.json')}
        self.assertEqual(names,set(doc['components']['messages']))
        for name in names:
            event_schema = read('contracts/schemas/events/'+name+'.v1.json')
            self.assertEqual(doc['channels'][name]['address'],event_schema['properties']['type']['const'])

    def test_event_producer_consumer_alignment(self):
        for event, flow in [('UserCreated','INT-08'),('EntitlementChanged','INT-09'),('AnalyticsEventAccepted','INT-10')]:
            producer = read('contracts/schemas/events/'+event+'.v1.json')['properties']['data']
            consumer = resolve('contracts/schemas/request/platform.v1.json#/$defs/'+flow)
            for key in ['properties','required','additionalProperties','allOf']:
                with self.subTest(event=event,key=key):
                    self.assertEqual(producer.get(key),consumer.get(key))

    def test_compatibility_guard_rejects_breaking_schema_changes(self):
        spec = importlib.util.spec_from_file_location('compatibility',ROOT/'scripts/check-contract-compatibility.py')
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        old = {'type':'object','required':['id'],'properties':{'id':{'type':'string'},'label':{'type':'string'}}}
        changed = copy.deepcopy(old)
        changed['properties']['id']['type'] = 'integer'
        self.assertTrue(module.changes(old,changed,'response'))
        changed = copy.deepcopy(old)
        changed['required'].append('label')
        self.assertTrue(module.changes(old,changed,'request'))
        changed = copy.deepcopy(old)
        changed['required'].remove('id')
        self.assertTrue(module.changes(old,changed,'response'))
        changed = copy.deepcopy(old)
        changed['description'] = 'Documentation-only change'
        self.assertEqual(module.changes(old,changed,'request'),[])
        self.assertTrue(module.changes({'type':'string'},{'type':'string','enum':['one']},'request'))
        self.assertEqual(module.changes({'type':'string','enum':['one']},{'type':'string'},'request'),[])
        closed = {**old,'additionalProperties':False}
        expanded = copy.deepcopy(closed)
        expanded['properties']['newField'] = {'type':'string'}
        self.assertTrue(module.changes(closed,expanded,'response'))


if __name__ == '__main__':
    unittest.main(verbosity=2)
