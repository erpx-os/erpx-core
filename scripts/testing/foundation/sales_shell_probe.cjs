const { chromium } = require('@playwright/test');
const fs = require('node:fs');
const assert = require('node:assert/strict');
const bundle = process.argv[2];
assert(bundle && fs.existsSync(bundle + '/shell_bg.wasm') && fs.existsSync(bundle + '/shell.js'), 'Pass the wasm-bindgen web output directory containing shell.js and shell_bg.wasm');
const { role, inbox, doc, health } = {
    "role": {
        "data": {
            "valid": true,
            "companyId": "co-a",
            "companySlug": "a",
            "companyName": "A Co",
            "options": [
                {
                    "id": "as-a",
                    "role": "employee",
                    "branchSlug": "hq",
                    "departmentSlug": "ops",
                    "modules": []
                }
            ],
            "selection": {
                "assignmentId": "as-a",
                "revision": 7,
                "assignmentVersion": 3
            },
            "context": {
                "iam": {
                    "permissions": [
                        "sales.orders",
                        "sales.read",
                        "sales.write",
                        "crm.read"
                    ]
                },
                "modules": [],
                "sections": [
                    {
                        "id": "sales",
                        "label": "Sales",
                        "permission": "sales.orders"
                    },
                    {
                        "id": "home",
                        "label": "Home"
                    }
                ],
                "expiresAt": 1893456000000
            },
            "userId": "fixture-a"
        }
    },
    "inbox": {
        "data": {
            "items": [
                {
                    "id": "n-a",
                    "category": "work",
                    "message": "Order inbox receipt",
                    "createdAt": 1,
                    "readAt": null,
                    "archivedAt": null,
                    "sourceType": "sales",
                    "sourceId": "o1",
                    "href": "/commerce/orders/o1"
                }
            ],
            "nextCursor": null,
            "hasMore": false
        }
    },
    "doc": {
        "order": {
            "kind": "sales",
            "id": "o1",
            "number": "SO-ONE",
            "party_id": "party-1",
            "party_name": "Party One",
            "currency": "THB",
            "state": "draft",
            "version": 1,
            "subtotal_minor": 100,
            "tax_minor": 0,
            "order_date": "2026-01-01",
            "due_date": "2026-01-02",
            "note": "Initial memo",
            "discount_approval_required": 0
        },
        "lines": [
            {
                "id": "line-1",
                "product_id": "prod-1",
                "tax_bps": 0,
                "sku": "SKU-1",
                "description": "Widget",
                "quantity_milli": 1000,
                "fulfilled_milli": 0,
                "price_minor": 100,
                "subtotal_minor": 100,
                "tax_minor": 0,
                "ordinal": 1,
                "item_type": "stock",
                "unit": "pcs"
            }
        ]
    },
    "health": {
        "client": {
            "apiMin": 1,
            "apiMax": 1,
            "schemaVersion": 1,
            "schemaMin": 1,
            "schemaMax": 1,
            "writesAllowed": true
        }
    }
};
const secondCompanyPages = new WeakSet();
const alt = structuredClone(role);
Object.assign(alt.data, { companyId: 'co-b', companySlug: 'b', companyName: 'B Co' });
alt.data.options[0].branchSlug = 'west';
alt.data.selection.assignmentId = alt.data.options[0].id = 'as-b';
const independent = structuredClone(doc);
independent.order.note = 'Independent A memo';
let updates = 0;
let pref = { sectionId: null, revision: 1 }, reads = 0, writes = 0;
async function run() {
    const browser = await chromium.launch({ channel: 'chrome', headless: true });
    const server = require('node:http').createServer((req, res) => {
        if (req.url !== '/shell_bg.wasm') {
            res.writeHead(404).end();
            return;
        }
        res.writeHead(200, { 'Content-Type': 'application/wasm' });
        fs.createReadStream(bundle + '/shell_bg.wasm').pipe(res);
    });
    try {
        await new Promise((resolve, reject) => server.once('error', reject).listen(3196, '127.0.0.1', resolve));
        const ctx = await browser.newContext({ serviceWorkers: 'block' });
        await ctx.route('**/*', async (r) => {
            const q = r.request(), u = new URL(q.url()), p = u.pathname;
            if (u.origin !== 'http://127.0.0.1:3196')
                return r.abort();
            if (p === '/')
                return r.fulfill({ contentType: 'text/html', body: '<!doctype html><html><body><div id="main"></div><script type="module">import init from "/shell.js";await init()</script></body></html>' });
            if (p === '/shell_bg.wasm')
                return r.continue();
            if (p === '/shell.js' || /^\/snippets\/[\w./-]+\.js$/.test(p))
                return r.fulfill({ path: bundle + p, contentType: 'text/javascript' });
            const isB = secondCompanyPages.has(q.frame().page());
            if (p === '/api/health')
                return r.fulfill({ json: health });
            if (p.endsWith('/work-roles/context'))
                return r.fulfill({ json: isB ? alt : role });
            if (p.endsWith('/workspace-preference')) {
                if (q.method() === 'GET')
                    reads++;
                else {
                    const body = q.postDataJSON();
                    assert.equal(body.expectedRevision, 1);
                    assert.equal(body.sectionId, 'sales');
                    pref = { sectionId: body.sectionId, revision: 2 };
                    writes++;
                }
                return r.fulfill({ json: { data: pref } });
            }
            if (p.endsWith('/commerce/editor-options'))
                return r.fulfill({ json: { data: { companyId: isB ? 'co-b' : 'co-a', currency: 'THB', parties: [], products: [], warehouses: [], nodes: [], priceLists: [], priceListItems: [] } } });
            if (p.endsWith('/commerce/orders/o1')) {
                assert.equal(q.headers()['x-erpx-context-company'], isB ? 'co-b' : 'co-a');
                assert.equal(q.headers()['x-erpx-context-assignment'], isB ? 'as-b' : 'as-a');
                if (q.method() === 'GET')
                    return r.fulfill({ json: { data: isB ? doc : independent } });
                assert(isB);
                const body = q.postDataJSON();
                assert.equal(body.note, 'Window two memo');
                assert.equal(body.expectedVersion, 1);
                assert(q.headers()['idempotency-key']);
                doc.order.note = body.note;
                doc.order.version++;
                updates++;
                return r.fulfill({ json: { data: { id: 'o1', version: doc.order.version } } });
            }
            if (p.endsWith('/inbox/notifications'))
                return r.fulfill({ json: inbox });
            return r.fulfill({ status: 404, json: { error: { code: 'NOT_FOUND' } } });
        });
        const page = await ctx.newPage();
        page.on('pageerror', e => console.log(e.message.slice(0, 350)));
        page.setDefaultTimeout(12000);
        await page.goto('http://127.0.0.1:3196/');
        const radio = page.locator('input[name=fx-start-section][value=sales]');
        await radio.check();
        await page.getByText('Save start page', { exact: true }).click();
        await page.waitForFunction(() => document.body.innerText.includes("Start page"));
        await page.waitForLoadState('networkidle');
        assert.equal(writes, 1);
        const before = reads;
        await page.reload();
        await radio.waitFor();
        assert(await radio.isChecked());
        assert(reads > before);
        console.log('Sales preference roundtrip PASS', reads, writes);
        const note = 'input[aria-label="Note in edit draft sales order"]';
        const openFromInbox = async (w) => {
            secondCompanyPages.add(w);
            w.setDefaultTimeout(6000);
            await w.goto('http://127.0.0.1:3196/');
            await w.locator('input[name=fx-start-section][value=sales]').waitFor();
            await w.getByRole('button', { name: 'Open area: All tasks', exact: true }).click();
            const row = w.locator('button.fx-row').filter({ hasText: 'Order inbox receipt' });
            await row.click();
            assert.equal(await row.getAttribute('aria-current'), 'true');
            await w.locator('button[id^="fx-tile-ctx-"][aria-label="Open area: Sales"]').click();
            console.log('Inbox order selected');
            await w.locator(note).waitFor();
        };
        const second = await ctx.newPage();
        await openFromInbox(second);
        assert.equal(await second.locator(note).inputValue(), 'Initial memo');
        await second.locator(note).fill('Window two memo');
        assert.equal(await page.locator(note).inputValue(), 'Independent A memo');
        const receipt = second.waitForResponse(r => r.url().endsWith('/commerce/orders/o1') && r.request().method() === 'POST');
        await second.getByText('Save draft', { exact: true }).last().click();
        assert.equal((await receipt).status(), 200);
        await second.waitForLoadState('networkidle');
        await second.close();
        const reopened = await ctx.newPage();
        await openFromInbox(reopened);
        assert.equal(await reopened.locator(note).inputValue(), 'Window two memo');
        assert.equal(updates, 1);
        await page.reload();
        await page.locator(note).waitFor();
        assert.equal(await page.locator(note).inputValue(), 'Independent A memo');
        console.log('Order second window reopen PASS');
    }
    finally {
        server.close();
        await browser.close();
    }
}
run().catch(e => { console.error(e); process.exitCode = 1; });
