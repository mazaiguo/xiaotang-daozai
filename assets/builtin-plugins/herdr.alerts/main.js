// herdr.alerts — herdr agent 状态 → 岛仔独立状态页(status owner)。
// 数据来自桥脚本写的 status.json(用户在插件详情里授权该文件后由宿主传入)。
// 桥:Desktop\herdr-daozai\bridge\herdr_daozai_bridge.py,每 20s 轮询 `hc ls --json`。
// 页面:每行一个 agent(状态圆点 + 空间/标签 + 状态 + 等待时长);pinned 常驻岛上一行;
// notice:agent 转入 blocked/done 时弹系统提醒(storage 去重,新一轮再弹)。

function clip(s, n) {
  s = String(s || "");
  return s.length > n ? s.slice(0, n - 1) + "…" : s;
}

var COLOR = { blocked: "#E05656", done: "#6EA674", working: "#D9B45C", idle: "#8A9099" };
var TEXT = { blocked: "等你", done: "完成", working: "工作中", idle: "空闲" };

function fmtWait(sec) {
  if (!(sec > 0)) return "";
  if (sec < 60) return "刚刚";
  if (sec < 3600) return Math.floor(sec / 60) + "分";
  if (sec < 86400) return Math.floor(sec / 3600) + "时" + Math.floor((sec % 3600) / 60) + "分";
  return Math.floor(sec / 86400) + "天";
}

function refresh(input) {
  var raw = input ? input.source : "";

  // 宿主可能把文件内容作为字符串、解析好的对象、或带 BOM 的文本传入,逐层兼容
  var text = "";
  if (typeof raw === "string") {
    text = raw;
  } else if (raw && typeof raw === "object") {
    if (typeof raw.text === "string") text = raw.text;
    else if (typeof raw.content === "string") text = raw.content;
    else return evalSnap(raw, input);
  }
  text = String(text).replace(/^\uFEFF/, "");
  if (!text) {
    return pageText("Herdr", "请在插件详情授权 status.json");
  }
  var snap;
  try {
    snap = JSON.parse(text);
  } catch (e) {
    // 诊断:页面直接显示拿到的内容前 40 字符,便于定位宿主格式
    var shown = "";
    for (var i = 0; i < 40 && i < text.length; i++) {
      var c = text.charCodeAt(i);
      shown += c >= 32 && c < 127 ? text.charAt(i) : "\\u" + c.toString(16);
    }
    return pageText("Herdr", "数据异常:" + clip(shown, 44));
  }
  return evalSnap(snap, input);
}

function evalSnap(snap, input) {
  var st = input && input.storage;
  if (!snap || typeof snap !== "object") {
    return pageText("Herdr", "数据格式不对", st);
  }
  if (snap.ok === false) {
    var err = snap.error ? clip(String(snap.error), 30) : "未知";
    return pageText("Herdr", "连接失败(" + err + ")", st);
  }
  if (snap.ok !== true) {
    // 宿主数据源状态对象(如 {"status":"unconfigured"} = 尚未授权文件)
    if (snap.status === "unconfigured") {
      return pageText("Herdr", "请在插件详情授权 status.json", st);
    }
    if (snap.status && snap.status !== "ok") {
      return pageText("Herdr", "数据源状态:" + clip(String(snap.status), 30), st);
    }
    var dump = "?";
    try { dump = JSON.stringify(snap) || "?"; } catch (e) { /* 循环引用等 */ }
    return pageText("Herdr", "结构待适配:" + clip(dump, 40), st);
  }

  var agents = snap.agents || [];
  var blocked = [];
  var working = 0;
  var doneCnt = 0;

  for (var i = 0; i < agents.length; i++) {
    var a = agents[i];
    if (a.status === "blocked") blocked.push(a);
    else if (a.status === "working") working++;
    else if (a.status === "done") doneCnt++;
  }

  // ---- 状态页 ----
  var summary = blocked.length > 0
    ? "▲ " + blocked.length + " 等你"
    : working > 0 ? "▶ " + working + " 工作中" : "无活跃";
  var out = buildPage(agents, blocked, summary);

  // ---- pinned 常驻岛上一行:无符号,彩色数字(红=等你 黄=工作中 绿=完成) ----
  out.pinned = pinCounts(blocked.length, working, doneCnt);

  // ---- notice:blocked/done 转变时弹系统提醒(岛上被歌词等占住时也能看到) ----
  var nz = notices(agents, input);
  if (nz.notices && nz.notices.length) out.notices = nz.notices;
  out.storage = nz.storage;
  return out;
}

// 弹提醒的去重状态:storage.seen 记每个 address 已提醒过的 `状态:turn`;
// blocked/done 才弹,id 拼上 turn——同一 agent 新一轮可再次提醒。
// 宿主按 id 去重且同一轮可并排转发多条,这里把本轮所有转变都带上;
// 一次刷新至多 8 条,超出部分宿主会截断(极端情况:数十个 agent 同轮翻转)。
// 首次运行(无 storage)只记基线,不弹历史状态;错误页不动 storage。
function notices(agents, input) {
  var prev = input && input.storage && input.storage.seen ? input.storage.seen : null;
  var seen = {};
  var notices = [];
  for (var i = 0; i < agents.length; i++) {
    var a = agents[i];
    var addr = a.address || a.where || String(i);
    var key = (a.status === "blocked" || a.status === "done")
      ? a.status + ":" + (a.turn || 0) : a.status;
    seen[addr] = key;
    if (!prev || prev[addr] === key) continue;
    if (a.status === "blocked") {
      notices.push({ id: "herdr-blocked-" + addr + "-" + (a.turn || 0),
        title: "Herdr 需要你", body: clip(a.where, 40) + " 停住等你处理" });
    } else if (a.status === "done") {
      notices.push({ id: "herdr-done-" + addr + "-" + (a.turn || 0),
        title: "Herdr 任务完成", body: clip(a.where, 40) + " 已完成" });
    }
  }
  return { notices: notices, storage: { seen: seen } };
}

// 岛面常驻 canvas:三个计数各上一个颜色(0 不显示);宿主规定常驻画布高 22、宽<=156
function pinCounts(blocked, working, doneCnt) {
  var groups = [[blocked, "#E05656"], [working, "#D9B45C"], [doneCnt, "#6EA674"]];
  var nodes = [];
  var x = 2;
  for (var i = 0; i < groups.length; i++) {
    if (!groups[i][0]) continue;
    nodes.push({ text: String(groups[i][0]), at: [x, 18], size: 18, weight: 700,
      fill: groups[i][1] });
    x += 24;
  }
  if (!nodes.length) return null;
  return { canvas: { width: x, fit_width: true, nodes: nodes } };
}

// 纯文本错误/提示页(透传 storage,避免宿主清掉提醒去重状态)
function pageText(label, msg, storage) {
  var out = {
    status: { state: "idle", label: label, summary: clip(msg, 64) },
    canvas: {
      height: 76,
      nodes: [
        { text: label, at: [20, 20], size: 13, weight: 700, fill: "$text" },
        { text: clip(msg, 46), at: [20, 44], size: 11, fill: "$muted", max_width: 340 },
      ],
    },
    pinned: null,
  };
  if (storage) out.storage = storage;
  return out;
}

// agent 列表页
function buildPage(agents, blocked, summary) {
  var nodes = [
    { text: "Herdr", at: [20, 20], size: 13, weight: 700, fill: "$text" },
    { text: summary, at: [360, 21], size: 11, align: "right",
      fill: blocked.length > 0 ? "#E05656" : "$muted" },
  ];
  var y = 48;
  if (blocked.length > 0) {
    var names = [];
    for (var k = 0; k < blocked.length && k < 2; k++) names.push(clip(blocked[k].where, 22));
    nodes.push({ rect: [20, y, 340, 28], r: 8, fill: "#22E05656" });
    nodes.push({ text: "▲ " + blocked.length + " 个 agent 等你:" + names.join("、"),
      at: [32, y + 8], size: 11, fill: "#E05656", max_width: 316 });
    y += 38;
  }
  if (agents.length === 0) {
    nodes.push({ text: "无活跃 agent", at: [20, y + 8], size: 11, fill: "$muted" });
    y += 32;
  } else {
    for (var i = 0; i < agents.length; i++) {
      var a = agents[i];
      nodes.push({ circle: [28, y + 16, 5], fill: COLOR[a.status] || COLOR.idle });
      nodes.push({ text: clip(a.where, 30), at: [44, y + 9], size: 11,
        fill: "$text", max_width: 220 });
      nodes.push({ text: TEXT[a.status] || a.status, at: [300, y + 10], size: 10,
        fill: COLOR[a.status] || "$muted", weight: a.status === "blocked" ? 700 : 400 });
      var wait = a.status === "blocked" ? fmtWait(a.since_sec) : "";
      if (wait) nodes.push({ text: wait, at: [360, y + 10], size: 10,
        fill: "$muted", align: "right" });
      y += 32;
    }
  }
  return {
    status: {
      state: "idle",
      label: "Herdr",
      summary: clip(summary, 64),
      alert: blocked.length > 0 ? clip(blocked[0].where, 48) : undefined,
    },
    canvas: { height: y + 12, nodes: nodes },
  };
}
