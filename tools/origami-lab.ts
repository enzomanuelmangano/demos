// Screenshots of the origami lab (app.contract's /lab/:spec) in headless Chrome with a real GPU.
//   bun tools/origami-lab.ts <out dir> <spec> [spec...]     (ORIGIN=http://127.0.0.1:5377, WAIT=ms, SHEET=columns)
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { launch, newPage } from "./web-perf/cdp.ts";

const [out, ...specs] = process.argv.slice(2);
const origin = process.env.ORIGIN ?? "http://127.0.0.1:5377";
const wait = Number(process.env.WAIT ?? 1200);
mkdirSync(out, { recursive: true });
const { cdp, kill } = await launch({ port: 9347 });
const page = await newPage(cdp, { width: 390, height: 844, mobile: true, dpr: 2 });
const logs: string[] = [];
page.on((e) => {
  if (e.method === "Runtime.consoleAPICalled" && ["error", "warning"].includes(e.params.type)) logs.push(e.params.args.map((a: any) => a.value ?? a.description).join(" "));
  if (e.method === "Runtime.exceptionThrown") logs.push(e.params.exceptionDetails.exception?.description ?? e.params.exceptionDetails.text);
});
for (const [i, spec] of specs.entries()) {
  await page.send("Page.navigate", { url: `${origin}/lab/${spec}` });
  await Bun.sleep(i === 0 ? wait + 4000 : wait);
  const { data } = await page.send("Page.captureScreenshot", { format: "png" });
  writeFileSync(join(out, `${spec}.png`), Buffer.from(data, "base64"));
}
// SHEET=<columns>: every capture on one contact sheet, sheet.png
if (process.env.SHEET) {
  const cols = Number(process.env.SHEET), w = Number(process.env.TILE ?? 260), h = Math.round(w * 844 / 390), rows = Math.ceil(specs.length / cols);
  const html = `<body style="margin:0;background:#222;display:grid;grid-template-columns:repeat(${cols},${w}px)">${specs.map((s) => `<div style="position:relative"><img src="file://${join(out, s + ".png")}" width=${w} height=${h} style="display:block"><span style="position:absolute;left:4px;top:2px;font:11px monospace;color:#000">${s}</span></div>`).join("")}</body>`;
  writeFileSync(join(out, "sheet.html"), html);
  const sheet = await newPage(cdp, { width: cols * w, height: rows * h, dpr: 1 });
  await sheet.send("Page.navigate", { url: `file://${join(out, "sheet.html")}` });
  await Bun.sleep(1500);
  const { data } = await sheet.send("Page.captureScreenshot", { format: "png" });
  writeFileSync(join(out, "sheet.png"), Buffer.from(data, "base64"));
}
if (logs.length) console.log([...new Set(logs)].slice(0, 12).join("\n"));
kill();
process.exit(0);
