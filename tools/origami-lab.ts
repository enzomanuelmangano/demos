// Screenshots of the origami lab (app.contract's /lab/:spec) in headless Chrome with a real GPU.
//   bun tools/origami-lab.ts <out dir> <spec> [spec...]     (ORIGIN=http://127.0.0.1:5377, WAIT=ms)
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
if (logs.length) console.log([...new Set(logs)].slice(0, 12).join("\n"));
kill();
process.exit(0);
