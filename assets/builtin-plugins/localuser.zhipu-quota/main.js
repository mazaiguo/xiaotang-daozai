// localuser.zhipu-quota — 智谱(Zhipu)额度独立状态页 + 岛面常驻。
// 数据源:本机 magpie 网关的卡片快照(用户授权 loopback 地址后由宿主请求,
// 经 input.source 传入,插件自己不发请求):
//   http://127.0.0.1:3425/v1/magpie/quotas/cards
// 注意:不要授权不带 kept=1 的 /v1/magpie/quotas——会触发 magpie 向上游刷新。
// 页面:5 小时窗口剩余大字展示,其余窗口(7 天/月度等)逐行小字;
// pinned 常驻岛上一行纯数字 `99`。不写入岛仔「AI 额度」面板(owner: status)。

function clip(s, n) {
  s = String(s || "");
  return s.length > n ? s.slice(0, n - 1) + "…" : s;
}

// 剩余分档配色:≥70 绿 / ≥30 琥珀 / 其余红
function heat(pct) {
  if (pct >= 70) return "#6EA674";
  if (pct >= 30) return "#D9B45C";
  return "#E05656";
}

// 找智谱账号卡与 5 小时窗口(跳过纯文本/钱包类窗口)
function pickZhipu(cards) {
  for (var i = 0; i < cards.length; i++) {
    var card = cards[i];
    if (!card || typeof card !== "object") continue;
    if (String(card.provider || "").toLowerCase() !== "zhipu") continue;
    var windows = card.windows || [];
    for (var j = 0; j < windows.length; j++) {
      var w = windows[j];
      if (!w || typeof w !== "object") continue;
      if (w.text === true) continue;
      if (typeof w.balance === "number" || w.unlimited === true) continue;
      if (/5\s*hour/i.test(String(w.name || ""))) return { card: card, win5h: w };
    }
  }
  return null;
}

// 窗口剩余百分比(快照可能只有 used,也可能直接给 remaining)
function usedPct(win) {
  var used;
  if (typeof win.used === "number") used = win.used;
  else if (typeof win.remaining === "number") used = 100 - win.remaining;
  else return null;
  if (used < 0) used = 0;
  if (used > 100) used = 100;
  return Math.round(100 - used);
}

// 重置时刻:优先用快照的 resetSecs(距重置秒数),退回解析 resetsAt ISO 串
function resetAt(win) {
  if (typeof win.resetSecs === "number" && win.resetSecs > 0) {
    return Math.floor(Date.now() / 1000) + win.resetSecs;
  }
  var ms = Date.parse(win.resetsAt);
  return isNaN(ms) ? null : Math.floor(ms / 1000);
}

function pad2(n) { return n < 10 ? "0" + n : String(n); }

// "13:31 重置 · 约4时52分后"
// 重置时刻固定按北京时间(UTC+8)显示:插件运行环境的本地时区不一定是东八区,
// 先把 epoch 平移 8 小时再用 UTC 取值,得到北京墙上时间。
function fmtReset(win) {
  var epoch = resetAt(win);
  if (!epoch) return "";
  var d = new Date(epoch * 1000 + 8 * 3600 * 1000);
  var hm = pad2(d.getUTCHours()) + ":" + pad2(d.getUTCMinutes());
  var sec = epoch - Math.floor(Date.now() / 1000);
  var rel = "";
  if (sec > 0) {
    if (sec < 3600) rel = "约" + Math.max(1, Math.round(sec / 60)) + "分后";
    else if (sec < 86400) rel = "约" + Math.floor(sec / 3600) + "时" +
      Math.floor((sec % 3600) / 60) + "分后";
    else rel = "约" + Math.floor(sec / 86400) + "天" +
      Math.floor((sec % 86400) / 3600) + "时后";
  }
  return hm + " 重置" + (rel ? " · " + rel : "");
}

function shortName(name) {
  // 常见英文名中文化:"7 days"→"7 天"、"MCP·Month"→"MCP·月"
  var s = String(name || "")
    .replace(/(\d+)\s*days?/i, "$1 天")
    .replace(/(\d+)\s*hours?/i, "$1 小时")
    .replace(/month/i, "月")
    .replace(/week/i, "周")
    .replace(/\s*·\s*/g, "·");
  return clip(s, 14);
}

function refresh(input) {
  var src = input ? input.source : null;
  var text = null;
  if (typeof src === "string") {
    text = src;
  } else if (src && typeof src === "object") {
    // 宿主包装:{ status:"ready", text:正文 }(对齐官方 magpie-quota 插件);
    // unconfigured=未授权,offline=地址不通
    if (src.status !== "ready" || typeof src.text !== "string") {
      var st = typeof src.status === "string" ? src.status : "";
      if (st === "offline") return unknown("magpie 未运行或地址不通");
      if (st && st !== "unconfigured") return unknown("数据源状态:" + clip(st, 20));
      return unknown("请在插件详情授权数据源");
    }
    text = src.text;
  }
  if (text === null) return unknown("请在插件详情授权数据源");
  text = text.replace(/^\uFEFF/, "");

  var data;
  try {
    data = JSON.parse(text);
  } catch (e) {
    return unknown("返回内容不是 JSON");
  }
  var cards = data && data.data;
  if (!cards || !cards.length) return unknown("卡片快照为空");

  var hit = pickZhipu(cards);
  if (!hit) return unknown("无智谱账号或无用量窗口");

  var out = buildPage(hit);
  var pct = usedPct(hit.win5h);
  out.pinned = pinNumber(pct);
  return out;
}

// 岛面常驻 canvas:大号加粗数字(醒目),分档上色;宿主规定常驻画布高 22、宽≤156
function pinNumber(pct) {
  if (pct === null) {
    return { canvas: { width: 24, fit_width: true,
      nodes: [{ text: "?", at: [2, 19], size: 17, weight: 700, fill: "$muted" }] } };
  }
  return { canvas: { width: 48, fit_width: true,
    nodes: [{ text: String(pct), at: [2, 20], size: 20, weight: 700, fill: heat(pct) }] } };
}

// 智谱额度页:头部 + 5h 大字 + 其余窗口逐行
function buildPage(hit) {
  var card = hit.card;
  var win5h = hit.win5h;
  var pct = usedPct(win5h);

  var nodes = [
    { text: "智谱额度", at: [20, 20], size: 13, weight: 700, fill: "$text" },
  ];
  var plan = clip(card.plan || card.name || "", 24);
  if (plan) {
    nodes.push({ text: plan, at: [360, 21], size: 11, align: "right",
      fill: "$muted", max_width: 200 });
  }

  var y = 46;
  if (pct === null) {
    nodes.push({ text: "5 小时窗口剩余未知", at: [20, y + 14], size: 15,
      weight: 700, fill: "$muted" });
    y += 44;
  } else {
    nodes.push({ text: pct + "%", at: [20, y + 4], size: 30, weight: 700,
      fill: heat(pct) });
    nodes.push({ text: "5 小时窗口剩余", at: [130, y + 26], size: 11, fill: "$muted" });
    y += 58;
    var rst = fmtReset(win5h);
    if (rst) {
      nodes.push({ text: rst, at: [20, y], size: 10, fill: "$muted", max_width: 340 });
      y += 24;
    }
  }

  // 其余窗口(7 天 / 月度 / 侧栏窗口)逐行小字
  var wins = card.windows || [];
  for (var i = 0; i < wins.length; i++) {
    var w = wins[i];
    if (w === win5h || !w || typeof w !== "object") continue;
    if (typeof w.balance === "number" || w.unlimited === true) continue;
    var p = usedPct(w);
    var line = shortName(w.name) + (p === null ? "" : " · 剩余 " + p + "%");
    var rst2 = fmtReset(w);
    if (rst2) line += " · " + rst2;
    nodes.push({ circle: [28, y + 10, 4], fill: p === null ? "#8A9099" : heat(p) });
    nodes.push({ text: clip(line, 46), at: [44, y + 4], size: 10,
      fill: p === null ? "$muted" : "$text", max_width: 330 });
    y += 26;
  }

  return {
    status: {
      state: "idle",
      label: "智谱额度",
      summary: pct === null ? "额度未知" : "5h 剩余 " + pct + "%",
    },
    canvas: { height: y + 12, nodes: nodes },
  };
}

// 额度未知:页面给原因,岛面显示占位(避免拿着旧数字误导)
function unknown(reason) {
  return {
    status: { state: "idle", label: "智谱额度", summary: "额度未知" },
    canvas: {
      height: 76,
      nodes: [
        { text: "智谱额度", at: [20, 20], size: 13, weight: 700, fill: "$text" },
        { text: "额度未知:" + clip(reason, 30), at: [20, 44], size: 11,
          fill: "$muted", max_width: 340 },
      ],
    },
    pinned: pinNumber(null),
  };
}
