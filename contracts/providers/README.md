# Provider boundaries

Status: source inventory and proposed adapters; vendor wire contracts are not certified here.

| Boundary | Current source | Current behavior / gap | Target |
|---|---|---|---|
| TMDB -> app | `services/tmdbService.js`, `controllers/movieController.js` | Axios responses and controller mapping; some calls have 8s timeout, others have no explicit timeout | Pin official provider response version and fixtures; INT-07 normalizes or quarantines, CAT-03 persists |
| OPhim / NguonC -> importer | `services/ophimService.js`, `services/nguoncService.js`, `scripts/crawlMovies.js` | External metadata and source URLs mapped to embedded episodes; no versioned provider schema | Per-provider raw payload schema and source ownership check before import |
| Image -> Supabase | `services/supabaseService.js`, `config/supabase.js` | External storage client initialized at import; external image download/upload boundary | Bounded content type/size, stored asset reference, provider errors mapped to Problem Details |
| SePay -> legacy Billing | `controllers/paymentController.js#sepayWebhook` | Optional API key check when configured; reads content/transferAmount/id/referenceCode; no HMAC verification in source | Select provider authentication using its official account/version documentation; keep raw bytes for verification; then normalize BILL-03 |
| Asset -> player | `public/js/playerEngine.js`, legacy movie/library views | Browser HLS/iframe links; source transport differs from Catalog public metadata DTO | INT-04 + INT-05 only promise signing for controlled media origins; external iframe/HLS needs a separate provider capability contract |

`docs/architecture/SECURITY_GATES.md` describes a desired HMAC header policy. That file alone does not prove SePay emits those headers. No claim about provider-supported HMAC or checkout behavior is made by the proposed placeholder security scheme.

Before marking any provider flow `VERIFIED`: pin vendor contract/version, save sanitized positive and malformed fixtures, test raw authentication, timeouts, retries, payload limits and mapping. Never fabricate missing titles/episode IDs/qualities to make a payload pass.
