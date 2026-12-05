/* Read-only inventory: parse source; load Mongoose model definitions (nếu còn) without connecting to MongoDB. */
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const acorn = require('acorn');
const root = path.resolve(__dirname, '..');
const read = file => fs.readFileSync(path.join(root, file), 'utf8');
const hash = file => crypto.createHash('sha256').update(read(file)).digest('hex');
function files(dir) {
    const fullPath = path.join(root, dir);
    if (!fs.existsSync(fullPath)) return [];
    return fs.readdirSync(fullPath, { withFileTypes: true }).flatMap(entry => {
        if (entry.name === 'node_modules' || entry.name === 'target' || entry.name.startsWith('.')) return [];
        const name = `${dir}/${entry.name}`;
        return entry.isDirectory() ? files(name) : [name];
    }).sort();
}
const BASELINE_SERVICES = new Set(['api-gateway', 'catalog-service', 'identity-service', 'user-activity-service']);
const isBaselineServiceFile = file => {
    if (!file.startsWith('services/')) return true;
    const parts = file.split('/');
    if (parts.length === 2) {
        return file !== 'services/bffService.js';
    }
    return BASELINE_SERVICES.has(parts[1]);
};
const BASELINE_PROXY_PATHS = new Set([
    '/api/auth', '/api/admin/movies', '/api/movies', '/api/favorites',
    '/api/history', '/api/preferences', '/api/payment', '/webhooks/sepay'
]);
function walk(node, visit) {
    if (!node || typeof node !== 'object') return;
    if (node.type) visit(node);
    for (const value of Object.values(node)) {
        if (Array.isArray(value)) value.forEach(item => walk(item, visit));
        else if (value && typeof value === 'object') walk(value, visit);
    }
}
function literals(node) {
    if (node?.type === 'Literal' && typeof node.value === 'string') return [node.value];
    if (node?.type === 'ArrayExpression') return node.elements.flatMap(literals);
    return [];
}
const routeFiles = [...files('routes'), ...files('services').filter(file => isBaselineServiceFile(file) && /\/src\/(routes\/.*|server)\.js$/.test(file))];
const mounts = new Map();
const declarations = [];
const proxies = [];
const sources = {};
for (const file of ['app.js', ...routeFiles]) {
    const source = read(file);
    sources[file] = hash(file);
    const ast = acorn.parse(source, { ecmaVersion: 'latest', sourceType: 'script', locations: true });
    const imports = {};
    walk(ast, node => {
        if (node.type === 'VariableDeclarator' && node.id.type === 'Identifier' && node.init?.callee?.name === 'require') {
            imports[node.id.name] = literals(node.init.arguments[0])[0];
        }
    });
    walk(ast, node => {
        if (node.type !== 'CallExpression' || node.callee.type !== 'MemberExpression') return;
        const object = node.callee.object.name;
        const method = node.callee.property.name;
        if (!['router', 'app', 'favoritesRouter', 'historyRouter', 'preferencesRouter'].includes(object)) return;
        const paths = literals(node.arguments[0]);
        if (!paths.length) return;
        if (method === 'use') {
            const proxy = node.arguments.find(arg => arg.type === 'CallExpression' && arg.callee.name === 'createProxyMiddleware');
            if (proxy && paths.some(p => BASELINE_PROXY_PATHS.has(p))) proxies.push({ file, line: node.loc.start.line, paths,
                middleware: node.arguments.slice(1).map(arg => source.slice(arg.start, arg.end)),
                status: 'SOURCE_OBSERVED', runtime_verified: false });
            for (const arg of node.arguments.slice(1)) {
                if (arg.type !== 'Identifier') continue;
                const imported = imports[arg.name];
                const dest = imported ? path.posix.normalize(path.posix.join(path.posix.dirname(file), imported)) + '.js' : null;
                const key = dest || `${path.posix.dirname(file)}/routes/activityRoutes.js#${arg.name}`;
                if (!mounts.has(key)) mounts.set(key, []);
                mounts.get(key).push(...paths);
            }
        } else if (['get', 'post', 'put', 'patch', 'delete', 'all'].includes(method)) {
            const args = node.arguments.slice(1).map(arg => source.slice(arg.start, arg.end));
            declarations.push({ file, line: node.loc.start.line, router: object, method: method.toUpperCase(), paths, handlers: args });
        }
    });
}
const join = (prefix, route) => ('/' + `${prefix}/${route}`.split('/').filter(Boolean).join('/'));
const routes = declarations.map(row => {
    const key = row.router.endsWith('Router') ? `${row.file}#${row.router}` : row.file;
    const prefixes = row.router === 'app' ? [''] : mounts.get(key) || [];
    const legacy = row.file.startsWith('routes/');
    return {
        route_id: `CURRENT-${crypto.createHash('sha256').update(JSON.stringify([row.file, row.router, row.method, row.paths])).digest('hex').slice(0, 12)}`,
        ...row,
        deployment: legacy ? 'legacy' : row.file.split('/')[1],
        effective_paths: [...new Set(prefixes.flatMap(prefix => row.paths.map(route => join(prefix, route))))].sort(),
        status: 'SOURCE_OBSERVED',
        runtime_verified: false
    };
});
const functionContracts = {};
for (const file of [...files('controllers'), ...files('services').filter(name => isBaselineServiceFile(name) && /\/src\/controllers\/.*\.js$/.test(name))]) {
    const source = read(file);
    const ast = acorn.parse(source, { ecmaVersion: 'latest', locations: true });
    walk(ast, node => {
        if (node.type !== 'AssignmentExpression' || node.left.type !== 'MemberExpression' || node.left.object.name !== 'exports') return;
        if (!['ArrowFunctionExpression', 'FunctionExpression'].includes(node.right.type)) return;
        const inputs = new Set();
        const responses = [];
        const stateCalls = new Set();
        walk(node.right, child => {
            if (child.type === 'VariableDeclarator' && child.id.type === 'ObjectPattern' && child.init?.type === 'MemberExpression' && child.init.object.name === 'req') {
                for (const prop of child.id.properties) if (prop.key) inputs.add(`${child.init.property.name}.${prop.key.name}`);
            }
            if (child.type === 'MemberExpression' && child.object.type === 'MemberExpression' && child.object.object.name === 'req') inputs.add(`${child.object.property.name}.${child.property.name || child.property.value}`);
            if (child.type === 'CallExpression' && child.callee.type === 'MemberExpression') {
                const method = child.callee.property.name;
                if (['json', 'render', 'redirect', 'send'].includes(method)) {
                    responses.push({ kind: method, expression: source.slice(child.start, child.end).slice(0, 500) });
                }
                if (/^(find|count|distinct|create|save|update|delete|insert|aggregate|seedDefault)/.test(method || '')) stateCalls.add(source.slice(child.callee.start, child.callee.end));
            }
        });
        functionContracts[`${file}#${node.left.property.name}`] = {
            file, symbol: node.left.property.name, line: node.loc.start.line,
            observed_input_fields: [...inputs].sort(), observed_outputs: responses,
            observed_state_calls: [...stateCalls].sort(),
            limitation: 'Lexical observations, not complete control-flow analysis or a validated JSON Schema. Read source for coercion, auth and branch semantics.'
        };
    });
}
const clientBoundaries = [];
const providerBoundaries = [];
for (const file of [...files('public/js'), ...files('views'), ...files('services').filter(name => isBaselineServiceFile(name) && /^services\/[^/]+\.js$/.test(name))]) {
    const source = read(file);
    sources[file] = hash(file);
    const isClient = file.startsWith('public/') || file.startsWith('views/');
    if (file.endsWith('.ejs')) {
        const forms = /<form\b[^>]*>/g;
        for (const match of source.matchAll(forms)) clientBoundaries.push({ file,
            line: source.slice(0, match.index).split('\n').length,
            kind: 'HTML form', expression: match[0], resolution: 'Template action/method requires rendered browser verification' });
        continue;
    }
    const ast = acorn.parse(source, { ecmaVersion: 'latest', sourceType: 'script', locations: true });
    walk(ast, node => {
        if (node.type !== 'CallExpression') return;
        const name = node.callee.name || node.callee.property?.name;
        const receiver = node.callee.object?.name;
        if (isClient && ['fetch','sendBeacon','loadSource'].includes(name)) clientBoundaries.push({file,line:node.loc.start.line,kind:name,expression:source.slice(node.start,node.end),resolution:'SOURCE_OBSERVED; dynamic values not evaluated'});
        if (!isClient && ['get','post','put','delete','request','upload','createClient'].includes(name) && ['axios','tmdbApi','supabase'].includes(receiver)) providerBoundaries.push({file,line:node.loc.start.line,kind:name,expression:source.slice(node.start,node.end),resolution:'SOURCE_OBSERVED; provider wire schema/version not pinned'});
    });
}
const modelFiles = [...files('models'), ...files('services').filter(file => isBaselineServiceFile(file) && /\/src\/models\/.*\.js$/.test(file))];
function clean(value, seen = new WeakSet()) {
    if (typeof value === 'function') return `[function ${value.name || 'anonymous'}]`;
    if (value instanceof RegExp) return value.toString();
    if (value && value.constructor && value.constructor.name === 'Schema') return '[nested schema: see expanded fields]';
    if (value && typeof value === 'object') {
        if (seen.has(value)) return '[circular]';
        seen.add(value);
        if (Array.isArray(value)) return value.map(item => clean(item, seen));
        return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, clean(v, seen)]));
    }
    return value;
}
function dictionary(schema, prefix = '') {
    return Object.entries(schema.paths).flatMap(([name, field]) => {
        const fieldName = prefix + name;
        const entry = { field: fieldName, type: field.instance, options: clean(field.options) };
        return field.schema ? [entry, ...dictionary(field.schema, `${fieldName}[].`)] : [entry];
    });
}
const storage = [];
const emptyModels = [];
for (const file of modelFiles) {
    sources[file] = hash(file);
    require('mongoose').deleteModel(/.*/); // chỉ cần khi repo còn model Mongoose
    const model = require(path.join(root, file));
    if (!model.schema) { emptyModels.push(file); continue; }
    const deployment = file.startsWith('models/') ? 'legacy' : file.split('/')[1];
    storage.push({ file, deployment, model: model.modelName, collection: model.collection.name,
        fields: dictionary(model.schema), indexes: clean(model.schema.indexes()),
        virtuals: Object.keys(model.schema.virtuals),
        note: 'Definition only. No database connection, index creation, constraint execution, or persisted data verification.' });
}
for (const file of [...files('controllers'), ...files('config'), ...files('middlewares'), ...files('services').filter(isBaselineServiceFile), ...files('scripts'), 'server.js', 'deploy/docker-compose.yml']) {
    if (/\.js$|\.yml$/.test(file) && file !== 'scripts/inspect-contract-source.cjs') sources[file] = hash(file);
}
const result = {
    inventory_version: 1,
    scope: 'Explicit Express route declarations and aliases; Mongoose definitions. Static assets, implicit HEAD/OPTIONS, cron and browser events are documented separately.',
    sources, routes, proxies, function_contracts: functionContracts, client_boundaries: clientBoundaries, provider_boundaries: providerBoundaries, storage, empty_models: emptyModels,
    summary: { declarations: routes.length, effective_routes: routes.reduce((n, row) => n + row.effective_paths.length, 0), models: storage.length }
};
if (process.argv.includes('--check')) {
    const saved = JSON.parse(read('architecture/flows/current-source.json'));
    if (JSON.stringify(saved) !== JSON.stringify(result)) {
        console.error('Source inventory drift. Inspect changes and refresh current-source.json with reviewed output of this script.');
        process.exitCode = 1;
    } else console.log(`Source inventory matches: ${result.summary.declarations} declarations, ${result.summary.effective_routes} mounted routes, ${storage.length} models.`);
} else process.stdout.write(JSON.stringify(result, null, 2) + '\n');
