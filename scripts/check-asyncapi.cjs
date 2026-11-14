const path = require('node:path');
// Install parser in a separate tooling directory; keep application dependencies untouched.
const { Parser, fromFile } = require('@asyncapi/parser');
(async () => {
    const file = path.resolve(__dirname, '../contracts/events/platform.asyncapi.yaml');
    const { document, diagnostics } = await fromFile(new Parser(), file).parse();
    const errors = diagnostics.filter(item => item.severity === 0);
    if (!document || errors.length) {
        console.error(JSON.stringify(errors.length ? errors : diagnostics, null, 2));
        process.exitCode = 1;
        return;
    }
    console.log('AsyncAPI 3.0 document and message schemas parsed successfully.');
    const warnings = diagnostics.filter(item => item.severity === 1);
    if (warnings.length) console.log(`${warnings.length} advisory style warnings; no specification errors.`);
})().catch(error => { console.error(error); process.exitCode = 1; });
