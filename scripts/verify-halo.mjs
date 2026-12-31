// Run after npm run build. Test the production Vue bundle with synthetic Tauri events.
import { readFileSync, readdirSync, mkdtempSync, writeFileSync, rmSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { spawnSync } from "node:child_process";

function testPage() {
  const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
  const find = selector => document.querySelector(selector);
  const click = async selector => { find(selector).click(); await wait(80); };
  const check = (ok, msg) => { if (!ok) throw Error(msg); };
  const initial = { watched: 0, waiting: 0, resuming: 0, attention: 0, unavailable: false };
  const settings = { lowQuota: 10, orbBreathing: "on" };
  const listeners = {};
  const callbacks = [];
  let mutations = 0;
  // Headless virtual time can leave rate updates pending until the compositor runs.
  const rates = [];
  const updateRate = Animation.prototype.updatePlaybackRate;
  Animation.prototype.updatePlaybackRate = function (rate) {
    rates.push(rate);
    updateRate.call(this, rate);
  };
  const account = {
    id: "test", email: "work@example.com", isActive: true, credentialState: "valid",
    fiveHour: { remainingPercent: 14 }, weekly: { remainingPercent: 65 },
  };
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" } },
    transformCallback(cb) { return callbacks.push(cb) - 1; },
    async invoke(name, args) {
      if (name === "plugin:event|listen") listeners[args.event] = callbacks[args.handler];
      if (["guardian_set", "update_settings", "switch_account"].includes(name)) mutations++;
      if (name === "get_settings") return settings;
      if (name === "update_settings") return { ...Object.assign(settings, args.settings) };
      if (name === "load_dashboard") return { accounts: [account], codexRunning: true };
      if (name === "set_window_mode") return { horizontal: "left", vertical: "down" };
      if (name === "guardian_signal") return initial;
      if (name === "guardian_list") return { watched: 3, rows: [], total: 0, pageSize: 12 };
      return true;
    },
  };

  async function run() {
    await wait(200);
    const orb = find(".persistent-orb");
    const stage = find(".stage");
    const animation = () => stage.getAnimations()[0];
    const clock = animation();
    const state = expected => check(orb.dataset.state === expected, expected + " got " + orb.dataset.state);
    const signal = async (extra, expected) => {
      listeners["guardian-signal"]({ payload: { ...initial, watched: 3, ...extra } });
      await wait(100);
      state(expected);
    };
    state("idle");
    await signal({}, "guarding");
    check(clock && clock === animation() && rates.at(-1) === 1, "shared clock");
    const opacity = (selector, pseudo) => Number(getComputedStyle(find(selector), pseudo).opacity);
    function frame(ms) {
      clock.currentTime = ms;
      check(opacity(".chatgpt-mark") === 1, "mark changed");
      return [opacity(".quota-orb", "::after"), opacity(".quota-breath-layer"), opacity(".process-indicator")];
    }
    clock.pause();
    const dim = frame(0), middle = frame(1000), bright = frame(2000), end = frame(4000);
    check(middle.every((value, i) => value > dim[i] && value < bright[i]), "interpolation");
    check(dim.every((value, i) => value < bright[i] && value === end[i]), "phase " + [dim, bright, end]);
    check(bright[0] - dim[0] > bright[1] - dim[1], "halo amplitude");
    clock.play();
    await signal({ waiting: 1 }, "waiting");
    await signal({ waiting: 1, resuming: 1 }, "resuming");
    check(clock === animation() && rates.at(-1) === 2, "clock rate on blue");
    await signal({ waiting: 1, resuming: 1, attention: 1 }, "attention");
    check(clock === animation() && rates.at(-1) === 4 / 3, "clock rate on red");
    orb.dispatchEvent(new MouseEvent("mouseenter"));
    await wait(500);
    check(find("button.signal-line").textContent.includes("1 个需要检查"), "hover");
    await click("button.signal-line");
    check(find(".mode-expanded .guardian"), "guardian shortcut");
    await click(".panel-actions button:last-child");
    await click(".tabs button:nth-child(3)");
    const openGuide = () => click(".guide-button");
    const sample = () => find(".preview .quota-orb");
    const previewClock = () => find(".preview").getAnimations()[0];
    const choice = index => click(".choices button:nth-child(" + index + ")");
    const group = index => click(".categories button:nth-child(" + index + ")");
    await openGuide();
    check(sample().dataset.halo === "attention", "initial status");
    check(find(".halo-guide").scrollHeight <= find(".halo-guide").clientHeight + 1, "guide overflow");
    check(new Set([...document.querySelectorAll("linearGradient")].map(g => g.id)).size === 4, "independent SVG gradients");
    const expected = [
      ["guarding", "#45E69C", .40, .76], ["low", "#FFD166", .51, .91],
      ["waiting", "#FF984F", .61, 1], ["resuming", "#6385FF", .50, 1],
      ["attention", "#FF6078", .65, 1], ["idle", "transparent", 0, 0],
    ];
    await click(".halo-guide .play");
    const preview = previewClock();
    check(preview.playState === "paused" && animation() === clock && clock.playState === "running", "separate pause");
    for (const [i, [name, color, base, peak]] of expected.entries()) {
      await choice(i + 1);
      check(sample().dataset.halo === name && sample().style.getPropertyValue("--halo-color") === color, "palette " + name);
      for (const [ms, level] of [[0,base],[2000,peak]]) {
        preview.currentTime = ms;
        check(Math.abs(opacity(".preview .quota-orb", "::after") - level) < .001, "opacity " + name);
      }
      check(orb.querySelector(".quota-orb").dataset.halo === "attention", "preview changed live orb");
    }
    await click(".halo-guide .play");
    check(preview.playState === "running", "resume preview");
    await group(2);
    for (const [i,name] of ["running","stopped","switching","error"].entries()) {
      await choice(i + 1);
      check(sample().querySelector(".process-dot." + name), "process " + name);
    }
    await group(3);
    check(sample().getAttribute("aria-label").includes("32%"), "five hour example");
    await choice(2);
    check(sample().getAttribute("aria-label").includes("25%"), "weekly example");
    check(mutations === 0, "preview changed settings or guardian");
    find(".halo-guide").dispatchEvent(new KeyboardEvent("keydown", { key:"Escape", bubbles:true }));
    await wait(100);
    check(!sample() && find(".mode-expanded .guide-button") && document.activeElement === find(".guide-button"), "return to orb tab");
    const toggle = () => click(".effects input");
    const motion = async value => {
      const select = find(".effects select");
      select.value = value;
      select.dispatchEvent(new Event("change"));
      await wait(100);
    };
    await motion("system");
    check(!!animation() !== matchMedia("(prefers-reduced-motion: reduce)").matches, "system motion preference");
    await motion("off");
    check(settings.orbBreathing === "off" && !animation(), "static mode");
    await toggle();
    check(!settings.guardianHalo && find(".quota-orb").style.getPropertyValue("--halo-color") === "transparent", "disable halo");
    await openGuide();
    check(previewClock().playState === "paused", "preview honors static preference");
    await click(".halo-guide .play");
    await choice(3);
    check(previewClock().playState === "running" && !animation() && !settings.guardianHalo, "preview while disabled");
    await click(".halo-guide .back");
    await motion("on");
    check(animation() && !settings.guardianHalo, "independent breathing");
    await toggle();
    const threshold = find(".slider:last-child input");
    threshold.value = 15;
    threshold.dispatchEvent(new Event("change"));
    await wait(100);
    state("attention");
    await signal({ waiting: 1 }, "waiting");
    await signal({}, "low");
    await signal({ watched: 0 }, "low");
    check(find(".signal-line").textContent.includes("5 小时剩余 14%"), "low quota reason");
    await signal({ unavailable: true }, "attention");
    await click(".tabs button:nth-child(4)");
    await click(".contents .toggle input");
    state("low");
    check(find(".signal-line").textContent.includes("暂停"), "paused");
    document.title = "PASS palette, opacity, priority, hover, 12 examples, isolated pause, Esc, settings";
  }
  run().catch(error => { document.title = "FAIL " + error.message; });
}

const edge = [process.env.EDGE_PATH, ...["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"]
  .map(key => join(process.env[key] || "", "Microsoft/Edge/Application/msedge.exe"))].find(path => path && existsSync(path));
if (!edge) throw Error("Set EDGE_PATH to the Edge executable");
const asset = ext => readFileSync(join("dist/assets", readdirSync("dist/assets").find(f => f.endsWith(ext))), "utf8");
const dir = mkdtempSync(join(tmpdir(), "cam-halo-"));
try {
  const html = join(dir, "test.html");
  writeFileSync(html, `<!doctype html><meta charset="utf-8"><title>pending</title><style>${asset(".css")}</style>
    <div id="app"></div><script>(${testPage.toString()})()</script><script type="module">${asset(".js")}</script>`);
  const result = spawnSync(edge, ["--headless=new", "--disable-gpu", "--no-first-run", "--user-data-dir=" + join(dir, "profile"),
    "--window-size=424,420", "--virtual-time-budget=10000", "--dump-dom", pathToFileURL(html).href],
    { encoding: "utf8", windowsHide: true, timeout: 30000 });
  if (result.error) throw result.error;
  const title = result.stdout.match(/<title>(.*?)<\/title>/)?.[1];
  if (!title?.startsWith("PASS")) throw Error(title ?? "No browser output");
  console.log(title);
} finally {
  rmSync(dir, { recursive: true, force: true, maxRetries: 5 });
}
