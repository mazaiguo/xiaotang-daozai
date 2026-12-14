use crate::app::{App, BAR_H, Cmd, Env};
use crate::extras::{Alert, AlertSource, BELOW_CARD_W};
use crate::paint::{self, Card, H};
use crate::plugin_notice::{Answer, Completion, Decision, Event, Interaction, MAX_SOURCES};
use crate::theme::{self, W, size};
use eframe::egui::{self, Color32};
use std::collections::VecDeque;

pub(crate) const DETAIL_HEIGHT: f32 = 204.0;
/// 岛下内容卡尺寸：无会话按钮、无换行且标题加正文能在一行放下时，
/// 用单行通知条（高 44，宽随内容 320–540）；否则用紧凑堆叠卡
/// （头部中心 22、正文从 36 起每行 15、底部留 13 或按钮行 + 上下各 10），
/// 长正文 8 行封顶卡内滚动。
pub(crate) fn detail_card_size(ctx: &egui::Context, notice: &Completion, status: bool, preview: bool, push_body: bool) -> (f32, f32) {
    let body = if !preview && !push_body {
        crate::tr!("通知正文已隐藏", "Notification body is hidden")
    } else if notice.markdown.trim().is_empty() {
        if notice.title.is_some() { crate::tr!("暂无详情", "No details available") } else { crate::tr!("没有可预览的回复正文", "No reply to preview") }
    } else {
        &notice.markdown
    };
    // 交互（审批/问答）内容行数不可预估，给满高度，卡内滚动。
    if notice.interaction.is_some() { return (BELOW_CARD_W, DETAIL_HEIGHT); }
    let measure = |text: &str, size: f32, weight: W|
        ctx.fonts(|fonts| fonts.layout(text.to_owned(), theme::font(size, weight), theme::WHITE, f32::INFINITY)).size().x;
    let title = notice_title(notice, status);
    if notice.session.is_none() && !body.contains('\n') {
        let title_w = measure(title, 12.0, W::Semibold);
        let body_w = measure(body.trim(), 10.5, W::Regular);
        if title_w + body_w <= 450.0 {
            return ((title_w + body_w + 90.0).clamp(320.0, 540.0), 44.0);
        }
    }
    let lines = ctx.fonts(|fonts| fonts.layout(body.to_owned(), theme::font(size::BODY, W::Regular), theme::WHITE, 312.0)).rows.len().max(1);
    let lines = lines.min(8) as f32;
    let height = if notice.session.is_some() { 36.0 + lines * 15.0 + 40.0 } else { 36.0 + lines * 15.0 + 13.0 };
    (BELOW_CARD_W, height.min(DETAIL_HEIGHT))
}
const MAX_UNREAD_PER_SOURCE: usize = 4;
const MAX_UNREAD: usize = MAX_SOURCES * MAX_UNREAD_PER_SOURCE;
const COLLAPSED_BADGES: usize = 3;
const RED_DOT: Color32 = Color32::from_rgb(255, 59, 48);
const STATUS_DOT: Color32 = Color32::from_rgb(85, 180, 255);

#[derive(Default)]
pub(crate) struct NoticeUi {
    unread: VecDeque<Completion>,
    status: Vec<Completion>,
    detail: Option<Completion>,
    /// 「以正文推送」且无交互的提醒卡：多张并排浮在岛下，直到人工关闭。
    pub(crate) info: Vec<Completion>,
    opening: Vec<(String, String)>,
    answers: Vec<Answer>,
    submitted: bool,
}

/// 岛下并排的正文推送卡上限：超出的最旧先收起。
const MAX_INFO_CARDS: usize = 4;

impl NoticeUi {
    /// 岛下内容卡的当前尺寸：能一行放下时用单行通知条，否则紧凑堆叠卡。
    #[cfg(windows)]
    pub(crate) fn detail_card_size(&self, ctx: &egui::Context, preview: bool) -> (f32, f32) {
        match self.detail.as_ref() {
            Some(notice) => {
                let status = self.is_status(&notice.source, &notice.id);
                detail_card_size(ctx, notice, status, preview, notice.push_body)
            }
            None => (BELOW_CARD_W, DETAIL_HEIGHT),
        }
    }

    pub(crate) fn item_count(&self) -> usize {
        self.unread.len() + self.status.len() + self.info.len()
    }

    fn entries(&self) -> impl Iterator<Item = (&Completion, bool)> {
        self.unread.iter().map(|notice| (notice, false))
            .chain(self.status.iter().map(|card| (card, true)))
            .chain(self.info.iter().map(|notice| (notice, false)))
    }

    fn sources(&self) -> Vec<(&Completion, bool)> {
        let mut sources: Vec<(&Completion, bool)> = Vec::new();
        for (notice, status) in self.entries() {
            if !sources.iter().any(|(current, _)| current.source == notice.source) {
                sources.push((notice, status));
            }
        }
        sources
    }

    pub(crate) fn collapsed_count(&self) -> usize {
        self.sources().len().min(COLLAPSED_BADGES)
    }

    /// 新增一张并排的正文推送卡：按来源+id 幂等，超上限收起最旧的。
    pub(crate) fn info_card(&mut self, completion: Completion) {
        if self.info.iter().any(|card| card.source == completion.source && card.id == completion.id) {
            return;
        }
        if self.info.len() >= MAX_INFO_CARDS {
            self.info.remove(0);
        }
        self.info.push(completion);
    }

    fn hide_content(&mut self) {
        for notice in self.unread.iter_mut().chain(&mut self.status).chain(self.detail.iter_mut()).chain(self.info.iter_mut()) {
            if !notice.push_body {
                hide_content(notice);
            }
        }
    }

    fn find(&self, source: &str, id: &str) -> Option<&Completion> {
        self.unread.iter().chain(&self.status).chain(self.detail.iter()).chain(self.info.iter()).find(|notice| {
            notice.source == source && notice.id == id
        })
    }

    fn is_status(&self, source: &str, id: &str) -> bool {
        self.status.iter().any(|card| card.source == source && card.id == id)
    }

    fn change_status(&mut self, source: &str, next: Option<Completion>) {
        let Some(index) = self.status.iter().position(|card| card.source == source) else {
            if let Some(card) = next {
                self.status.push(card);
            }
            return;
        };
        let previous = &self.status[index];
        let same_action = next.as_ref().is_some_and(|card| card.id == previous.id && card.session == previous.session);
        if !same_action {
            self.opening.retain(|(s, i)| s != source || i != &previous.id);
        }
        if self.detail.as_ref().is_some_and(|card| card.source == source && card.id == previous.id) {
            self.detail = if same_action { next.clone() } else { None };
            if !same_action {
                self.answers.clear();
                self.submitted = false;
            }
        }
        if let Some(card) = next {
            self.status[index] = card;
        } else {
            self.status.remove(index);
        }
    }
}

impl App {
    pub(crate) fn receive_plugin_notice(&mut self, event: Event) {
        if !self.settings.notifications {
            return;
        }
        match event {
            Event::Completed(mut completion) => {
                if self.plugin_notice_ui.find(&completion.source, &completion.id).is_some() {
                    return;
                }
                // 「以正文推送」的插件提醒始终显示标题和正文。
                if !self.settings.notification_preview && !completion.push_body {
                    hide_content(&mut completion);
                }
                let alert = Alert {
                    title: completion.name.clone(),
                    source: AlertSource::Plugin { source: completion.source.clone(), id: completion.id.clone() },
                    body: String::new(),
                    page: usize::MAX,
                    at: self.t,
                    duration: 4.5,
                    bluetooth: None,
                    meeting: None,
                    unread: None,
                };
                let source = &completion.source;
                let oldest_from_source = self.plugin_notice_ui.unread.iter().enumerate()
                    .filter(|(_, notice)| &notice.source == source)
                    .nth(MAX_UNREAD_PER_SOURCE - 1)
                    .map(|(index, _)| index);
                if let Some(index) = oldest_from_source {
                    let removed = self.plugin_notice_ui.unread.remove(index).unwrap();
                    self.clear_plugin_notice_alerts(Some(&removed.source), Some(&removed.id));
                } else if self.plugin_notice_ui.unread.len() == MAX_UNREAD {
                    let removed = self.plugin_notice_ui.unread.pop_back().unwrap();
                    self.clear_plugin_notice_alerts(Some(&removed.source), Some(&removed.id));
                }
                // 以正文推送的提醒直接作为并排卡片浮在岛下，不必再点「查看详情」，
                // 也不另发横幅、不占用岛体；多条同时到达就同时展示。
                // 侧边停靠没有岛下空间，保持原行为：进未读并在展开面板显示内容卡。
                // 其余提醒照常进未读队列并走横幅。
                let push_body=completion.push_body;
                let (source,id)=(completion.source.clone(),completion.id.clone());
                if push_body && !self.side() {
                    self.plugin_notice_ui.info_card(completion);
                } else {
                    self.plugin_notice_ui.unread.push_front(completion);
                    if push_body {
                        self.show_plugin_notice_detail(&source,&id);
                    } else {
                        self.enqueue_alert(alert, false);
                    }
                }
            }
            Event::StatusChanged { source, mut card } => {
                if !self.settings.notification_preview {
                    if let Some(card) = &mut card {
                        hide_content(card);
                    }
                }
                let offered = card.as_ref().is_some_and(|card| card.interaction.is_some())
                    && !self.plugin_notice_ui.status.iter().any(|old| {
                        card.as_ref().is_some_and(|next| old.source == next.source && old.id == next.id)
                    });
                self.plugin_notice_ui.change_status(&source, card);
                if offered && self.plugin_notice_ui.detail.is_none() {
                    self.reveal_unread();
                }
            }
            Event::Opened { source, id, ok } => {
                let previous = self.plugin_notice_ui.opening.len();
                self.plugin_notice_ui.opening.retain(|(s, i)| *s != source || *i != id);
                if self.plugin_notice_ui.opening.len() == previous {
                    return;
                }
                let status = self.plugin_notice_ui.is_status(&source, &id);
                if ok {
                    if !status {
                        self.mark_plugin_notice_read(&source, &id);
                        if self.plugin_notice_ui.detail.as_ref().is_some_and(|notice| notice.source == source && notice.id == id) {
                            self.plugin_notice_ui.detail = None;
                        }
                    }
                } else {
                    let generic = status || self.plugin_notice_ui.find(&source, &id).is_some_and(|notice| notice.title.is_some());
                    self.messenger_unavailable(if generic { crate::tr!("暂时无法执行操作", "Action is currently unavailable") } else { crate::tr!("暂时无法打开会话", "Unable to open conversation") });
                }
            }
        }
    }

    pub(crate) fn remove_plugin_notice_source(&mut self, source: &str) {
        self.plugin_notice_ui.unread.retain(|notice| notice.source != source);
        self.plugin_notice_ui.status.retain(|card| card.source != source);
        self.plugin_notice_ui.info.retain(|card| card.source != source);
        self.plugin_notice_ui.opening.retain(|(id, _)| id != source);
        if self.plugin_notice_ui.detail.as_ref().is_some_and(|notice| notice.source == source) {
            self.plugin_notice_ui.detail = None;
            self.plugin_notice_ui.answers.clear();
            self.plugin_notice_ui.submitted = false;
        }
        self.clear_plugin_notice_alerts(Some(source), None);
    }

    fn mark_plugin_notice_read(&mut self, source: &str, id: &str) {
        self.plugin_notice_ui.unread.retain(|notice| notice.source != source || notice.id != id);
        self.clear_plugin_notice_alerts(Some(source), Some(id));
    }

    fn clear_plugin_notice_alerts(&mut self, source: Option<&str>, id: Option<&str>) {
        let matches_notice = |alert: &Alert| match &alert.source {
            AlertSource::Plugin { source: s, id: i } => source.is_none_or(|want| want == s) && id.is_none_or(|want| want == i),
            _ => false,
        };
        self.alerts.retain(|alert| !matches_notice(alert));
        if self.notice.as_ref().is_some_and(matches_notice) {
            self.notice = None;
        }
        if self.hud_notice.as_ref().is_some_and(matches_notice) {
            self.hud_notice = None;
        }
    }

    pub(crate) fn plugin_notice_detail_open(&self) -> bool {
        self.plugin_notice_ui.detail.is_some()
    }

    /// 关闭岛下（或面板内）的内容卡，并清空未提交的作答。
    pub(crate) fn close_plugin_notice_detail(&mut self) {
        self.plugin_notice_ui.detail = None;
        self.plugin_notice_ui.answers.clear();
        self.plugin_notice_ui.submitted = false;
    }

    /// 关闭一张岛下插件卡：内容卡走 close_plugin_notice_detail，并排卡从列表移除。
    pub(crate) fn close_plugin_card(&mut self, source: &str, id: &str) {
        if self.plugin_notice_ui.detail.as_ref().is_some_and(|card| card.source == source && card.id == id) {
            self.close_plugin_notice_detail();
        }
        self.plugin_notice_ui.info.retain(|card| card.source != source || card.id != id);
    }

    pub(crate) fn tick_plugin_notices(&mut self, ctx: &egui::Context, env: &Env) {
        self.set_plugin_notice_screen_locked(env.screen_locked);
        if !self.settings.notifications {
            self.plugin_notice_ui = NoticeUi::default();
            self.clear_plugin_notice_alerts(None, None);
            return;
        }
        if !self.settings.notification_preview || env.screen_locked {
            self.plugin_notice_ui.hide_content();
            self.plugin_notice_ui.answers.clear();
            self.plugin_notice_ui.submitted = false;
        }
        if self.plugin_notice_detail_open() && (env.screen_locked || env.fullscreen_hidden
            || ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))) {
            self.close_plugin_notice_detail();
        }
    }

    fn show_plugin_notice_detail(&mut self, source: &str, id: &str) {
        if let Some(notice) = self.plugin_notice_ui.find(source, id).cloned() {
            if !self.plugin_notice_ui.is_status(source, id) {
                self.mark_plugin_notice_read(source, id);
            }
            self.plugin_notice_ui.detail = Some(notice);
            self.plugin_notice_ui.answers.clear();
            self.plugin_notice_ui.submitted = false;
            // 岛收起时内容卡浮在岛下，不再整块展开岛；已展开或侧边停靠时仍在面板内显示。
            if self.open || self.side() {
                self.reveal_unread();
            }
        }
    }

    fn open_plugin_notice(&mut self, source: &str, id: &str, cmds: &mut Vec<Cmd>) {
        if self.plugin_notice_ui.opening.iter().any(|(s, i)| s == source && i == id) {
            return;
        }
        let session = self.plugin_notice_ui.find(source, id).and_then(|notice| notice.session.clone());
        if let Some(session) = session.filter(|value| !value.is_empty()) {
            self.plugin_notice_ui.opening.push((source.into(), id.into()));
            cmds.push(Cmd::OpenPluginNotice { source: source.into(), id: id.into(), session });
        } else {
            self.show_plugin_notice_detail(source, id);
        }
    }

    pub(crate) fn draw_plugin_notice_banner(&mut self, c: &Card, alert: &Alert, source: &str, id: &str, cmds: &mut Vec<Cmd>) {
        let Some(notice) = self.plugin_notice_ui.find(source, id) else { return; };
        source_icon(c, 22.0, 22.0, notice);
        c.centered_text(42.0, 14.0, &c.fit(&alert.title, 11.0, W::Semibold, 84.0), 11.0, W::Semibold, theme::WHITE, H::Left);
        // 以正文推送的提醒，横幅第二行直接显示消息内容的首行。
        let body = notice.markdown.lines().next().unwrap_or("").trim();
        let push_body = notice.push_body && !body.is_empty();
        let preview = (self.settings.notification_preview || notice.push_body) && !notice.markdown.trim().is_empty();
        let session = notice.session.is_some();
        let caption = if push_body { body } else { notice_title(notice, false) };
        let caption_width = if session && preview { 84.0 } else if session || preview { 154.0 } else { 223.0 };
        c.centered_text(42.0, 30.0, &c.fit(caption, 10.5, W::Regular, caption_width), 10.5, W::Regular, theme::GRAY, H::Left);
        let open = session && button(c, 204.0, 10.0, 64.0, action_label(notice, false), ("notice-banner-open", source, id));
        let details_label = if notice.title.is_some() { crate::tr!("查看详情", "Details") } else { crate::tr!("查看回复", "View reply") };
        let details = preview && button(c, if session { 132.0 } else { 204.0 }, 10.0, 66.0, details_label, ("notice-banner-body", source, id));
        let close = button(c, 274.0, 10.0, 47.0, crate::tr!("关闭", "Close"), ("notice-banner-close", source, id));
        if close {
            self.notice = None;
        } else if details {
            self.show_plugin_notice_detail(source, id);
        } else if open {
            self.open_plugin_notice(source, id, cmds);
        }
    }

    pub(crate) fn draw_plugin_notice_capsule(&mut self, c: &Card, offset: usize, slot: f32, height: f32, scroll: f32, width: f32, cmds: &mut Vec<Cmd>) {
        let mut clicked = None;
        for (index, (notice, status)) in self.plugin_notice_ui.entries().enumerate() {
            let x = width / 2.0;
            let y = 2.0 + slot * ((offset + index) as f32 + 0.5) - scroll;
            if y < -slot || y > height + slot { continue; }
            source_icon(c, x, y, notice);
            c.circle(x + 10.0, y - 9.0, 2.6, if status { STATUS_DOT } else { RED_DOT });
            if c.hit(0.0, y - slot / 2.0, width, slot, ("plugin-capsule", &notice.source, &notice.id))
                .on_hover_text(format!("{} · {}", notice.name, notice_title(notice, status))).clicked() {
                clicked = Some((notice.source.clone(), notice.id.clone(), status));
            }
        }
        if let Some((source, id, status)) = clicked {
            if self.plugin_notice_ui.info.iter().any(|card| card.source == source && card.id == id) {
                // 并排的正文推送卡已在岛下展示：点图标整组收起。
                self.plugin_notice_ui.info.retain(|card| card.source != source);
            } else if status {
                self.show_plugin_notice_detail(&source, &id);
            } else {
                self.open_plugin_notice(&source, &id, cmds);
            }
        }
    }

    pub(crate) fn draw_plugin_notice_stack(&mut self, c: &Card, horizontal: bool, offset: usize, step: f32, length: f32, cmds: &mut Vec<Cmd>) {
        let sources = self.plugin_notice_ui.sources();
        let count = sources.len().min(COLLAPSED_BADGES);
        let mut expand = false;
        let mut clicked = None;
        for (i, &(notice, status)) in sources.iter().take(count).enumerate() {
            let index = offset + i;
            let (x, y) = if horizontal { (16.0 + step * index as f32, 14.0) } else { (16.0, 14.0 + step * index as f32) };
            let multiple_sources = i + 1 == count && sources.len() > count;
            if multiple_sources {
                c.centered_text(x, y, "+", 14.0, W::Semibold, theme::WHITE, H::Center);
            } else {
                source_icon(c, x, y, notice);
            }
            c.circle(x + 8.0, y - 7.0, 2.6, if status { STATUS_DOT } else { RED_DOT });
            let center = if horizontal { x } else { y };
            let start = if index == 0 { 0.0 } else { center - step / 2.0 };
            let end = if i + 1 == count { length } else { center + step / 2.0 };
            let id = ("plugin-stack", &notice.source);
            let hit = if horizontal { c.hit(start, 0.0, end - start, BAR_H, id) } else { c.hit(0.0, start, 32.0, end - start, id) };
            let multiple_notices = self.plugin_notice_ui.entries().filter(|(item, _)| item.source == notice.source).take(2).count() > 1;
            let label = if multiple_sources || multiple_notices { crate::tr!("展开查看提醒与状态", "Open notifications and status").into() } else { format!("{} · {}", notice.name, notice_title(notice, status)) };
            if hit.on_hover_text(label).clicked() {
                if multiple_sources || multiple_notices {
                    expand = true;
                } else {
                    clicked = Some((notice.source.clone(), notice.id.clone(), status));
                }
            }
        }
        if expand {
            self.reveal_unread();
        } else if let Some((source, id, status)) = clicked {
            if self.plugin_notice_ui.info.iter().any(|card| card.source == source && card.id == id) {
                // 并排的正文推送卡已在岛下展示：点图标整组收起。
                self.plugin_notice_ui.info.retain(|card| card.source != source);
            } else if status {
                self.show_plugin_notice_detail(&source, &id);
            } else {
                self.open_plugin_notice(&source, &id, cmds);
            }
        }
    }

    pub(crate) fn draw_plugin_notice_detail(&mut self, c: &Card, cmds: &mut Vec<Cmd>) {
        let Some(notice) = self.plugin_notice_ui.detail.clone() else { return; };
        self.draw_plugin_notice_card(c, &notice, cmds);
    }

    /// 绘制一张插件提醒卡：岛下的内容卡与并排的正文推送卡共用。
    /// 控件 id 按「来源+id」区分，多张卡同屏互不覆盖响应；✕ 只收起自己这张。
    pub(crate) fn draw_plugin_notice_card(&mut self, c: &Card, notice: &Completion, cmds: &mut Vec<Cmd>) {
        let status = self.plugin_notice_ui.is_status(&notice.source, &notice.id);
        let body = if !self.settings.notification_preview && !notice.push_body {
            crate::tr!("通知正文已隐藏", "Notification body is hidden")
        } else if notice.markdown.trim().is_empty() {
            if notice.title.is_some() { crate::tr!("暂无详情", "No details available") } else { crate::tr!("没有可预览的回复正文", "No reply to preview") }
        } else {
            &notice.markdown
        };
        // 岛下浮卡与展开面板宽度不同，布局按实际卡宽排。
        let card_w = c.painter.clip_rect().width() / c.s;
        let card_h = c.painter.clip_rect().height() / c.s;
        let close_id = ("plugin-detail-close", &notice.source, &notice.id);
        // 单行通知条：图标 + 标题 + 正文同一行，✕ 收尾。
        if card_h < 60.0 {
            let cy = card_h / 2.0;
            source_icon(c, 22.0, cy, notice);
            let title = c.fit(notice_title(notice, status), 12.0, W::Semibold, (card_w * 0.55).max(80.0));
            let title_w = c.text_w(&title, 12.0, W::Semibold);
            c.centered_text(40.0, cy, &title, 12.0, W::Semibold, theme::WHITE, H::Left);
            let body_x = 40.0 + title_w + 10.0;
            c.centered_text(body_x, cy, &c.fit(body, 10.5, W::Regular, (card_w - 38.0 - body_x).max(20.0)), 10.5, W::Regular, theme::GRAY, H::Left);
            if crate::paint::close_button(c, card_w - 22.0, cy, close_id) {
                let (source, id) = (notice.source.clone(), notice.id.clone());
                self.close_plugin_card(&source, &id);
            }
            return;
        }
        // 与起身/喝水/新消息卡同款：图标与标题在顶行、正文灰字直接排、有会话时按钮沉底。
        source_icon(c, 24.0, 22.0, notice);
        c.centered_text(42.0, 22.0, &c.fit(notice_title(notice, status), 12.0, W::Semibold, card_w - 92.0), 12.0, W::Semibold, theme::WHITE, H::Left);
        let close = crate::paint::close_button(c, card_w - 22.0, 22.0, close_id);
        if close {
            let (source, id) = (notice.source.clone(), notice.id.clone());
            self.close_plugin_card(&source, &id);
            return;
        }
        if self.settings.notification_preview && notice.interaction.is_some() && self.plugin_notice_ui.detail.as_ref().is_some_and(|card| card.source == notice.source && card.id == notice.id) {
            self.draw_plugin_notice_interaction(c, cmds);
            return;
        }
        // 正文紧贴标题下方，无嵌套底色；长内容超出卡高的部分在卡内滚动。
        let body_bottom = if notice.session.is_some() { card_h - 40.0 } else { card_h - 13.0 };
        let rect = c.rect(24.0, 36.0, (card_w - 48.0).max(40.0), (body_bottom - 36.0).max(15.0));
        let scroll_id = egui::Id::new(("plugin-notice-markdown", &notice.source, &notice.id));
        let mut ui = egui::Ui::new(c.ui.ctx().clone(), scroll_id, egui::UiBuilder::new()
            .max_rect(rect).layer_id(c.painter.layer_id()).style(c.ui.style().clone()));
        ui.set_clip_rect(rect.intersect(c.painter.clip_rect()));
        egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(rect.height()).show(&mut ui, |ui| {
            draw_markdown(ui, body);
        });
        if notice.session.is_some() {
            let open = button(c, card_w - 94.0, card_h - 30.0, 74.0, action_label(notice, status), ("plugin-detail-open", &notice.source, &notice.id));
            if open {
                let (source, id) = (notice.source.clone(), notice.id.clone());
                self.open_plugin_notice(&source, &id, cmds);
            }
        }
    }

    fn draw_plugin_notice_interaction(&mut self, c: &Card, cmds: &mut Vec<Cmd>) {
        let notice_ui = &mut self.plugin_notice_ui;
        let notice = notice_ui.detail.as_ref().unwrap();
        let offer = notice.interaction.as_ref().unwrap();
        let card_w = c.painter.clip_rect().width() / c.s;
        let bottom_y = c.painter.clip_rect().height() / c.s - 30.0;
        let body = c.rect(24.0, 36.0, (card_w - 48.0).max(40.0), (bottom_y - 42.0).max(15.0));
        let id = egui::Id::new(("plugin-notice-interaction", &notice.source, &notice.id));
        let mut ui = egui::Ui::new(c.ui.ctx().clone(), id, egui::UiBuilder::new()
            .max_rect(body).layer_id(c.painter.layer_id()).style(c.ui.style().clone()));
        ui.set_clip_rect(body.intersect(c.painter.clip_rect()));
        egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(body.height()).show(&mut ui, |ui| {
            ui.add_enabled_ui(c.live && !notice_ui.submitted, |ui| match offer {
                Interaction::Approval { tool, cwd, operation, reason } => {
                    ui.label(egui::RichText::new(tool).strong());
                    if !reason.is_empty() { ui.label(reason); }
                    if !cwd.is_empty() { ui.label(cwd); }
                    if operation.is_empty() {
                        ui.label("回客户端查看完整操作");
                    } else {
                        ui.add(egui::Label::new(operation).wrap());
                    }
                }
                Interaction::Question { questions } => {
                    if notice_ui.answers.is_empty() {
                        notice_ui.answers = questions.iter().map(|q| Answer { id: q.id.clone(), ..Answer::default() }).collect();
                    }
                    for (index, (q, answer)) in questions.iter().zip(&mut notice_ui.answers).enumerate() {
                        if index > 0 { ui.separator(); }
                        ui.label(egui::RichText::new(&q.prompt).strong());
                        if !q.detail.is_empty() { ui.label(&q.detail); }
                        for option in &q.options {
                            let selected = answer.selected.contains(&option.label);
                            let row = ui.selectable_label(selected, &option.label).on_hover_text(&option.description);
                            if row.clicked() {
                                if selected {
                                    answer.selected.retain(|value| value != &option.label);
                                } else {
                                    if !q.multiple {
                                        answer.selected.clear();
                                        answer.custom.clear();
                                    }
                                    answer.selected.push(option.label.clone());
                                }
                            }
                        }
                        let edit = ui.add(egui::TextEdit::singleline(&mut answer.custom).id_salt((&notice.source, &notice.id, &q.id))
                            .hint_text("自填答案").char_limit(1000));
                        if edit.clicked() || edit.gained_focus() { cmds.push(Cmd::Focus); }
                        if edit.changed() && !q.multiple && !answer.custom.trim().is_empty() {
                            answer.selected.clear();
                        }
                    }
                }
            });
        });
        if notice_ui.submitted {
            c.centered_text(22.0, bottom_y + 15.0, "等待接入端接收", size::SMALL, W::Regular, theme::GRAY, H::Left);
            return;
        }
        let right_x = card_w - 98.0;
        let deny_x = right_x - 84.0;
        let decision = if button(c, 20.0, bottom_y, 90.0, "交回客户端", "plugin-notice-return") {
            Some(Decision::ReturnToClient)
        } else {
            match offer {
                Interaction::Approval { .. } => {
                    if button(c, deny_x, bottom_y, 76.0, "拒绝", "plugin-notice-deny") {
                        Some(Decision::Deny)
                    } else if offer.accepts(&Decision::AllowOnce)
                        && button(c, right_x, bottom_y, 90.0, "同意本次", "plugin-notice-allow") {
                        Some(Decision::AllowOnce)
                    } else {
                        None
                    }
                }
                Interaction::Question { .. } => {
                    let decision = Decision::Answer { answers: notice_ui.answers.clone() };
                    (offer.accepts(&decision) && button(c, right_x, bottom_y, 90.0, "发送答案", "plugin-notice-answer")).then_some(decision)
                }
            }
        };
        if let Some(decision) = decision {
            let (source, id) = (notice.source.clone(), notice.id.clone());
            self.plugin_notice_ui.submitted = self.submit_plugin_notice_decision(&source, &id, decision);
            if !self.plugin_notice_ui.submitted {
                self.messenger_unavailable("请求已失效，请回到会话");
            }
        }
    }
}

fn hide_content(notice: &mut Completion) {
    if let Some(title) = &mut notice.title {
        title.clear();
    }
    notice.markdown.clear();
    notice.action_label = None;
    notice.interaction = None;
}

fn notice_title(notice: &Completion, status: bool) -> &str {
    match notice.title.as_deref() {
        Some(title) if !title.is_empty() => title,
        _ if status => crate::tr!("当前状态", "Current status"),
        Some(_) => crate::tr!("收到新通知", "New notification"),
        None => crate::tr!("本轮已结束", "Run finished"),
    }
}

fn action_label(notice: &Completion, status: bool) -> &str {
    notice.action_label.as_deref().unwrap_or(if status { crate::tr!("执行操作", "Run action") } else if notice.title.is_some() { crate::tr!("打开", "Open") } else { crate::tr!("回会话", "Go to chat") })
}

fn button(c: &Card, x: f32, y: f32, width: f32, text: &str, id: impl std::hash::Hash) -> bool {
    let hit = c.hit(x, y, width, 24.0, id);
    let (hover, press) = c.hover_t(&hit);
    let inner = c.scaled(x + width / 2.0, y + 12.0, 1.0 - 0.05 * press);
    inner.fill(x, y, width, 24.0, 12.0, paint::mix(theme::BTN, theme::BTN_HOVER, hover));
    inner.centered_text(x + width / 2.0, y + 12.0, &c.fit(text, size::SMALL, W::Semibold, width - 10.0), size::SMALL, W::Semibold, theme::WHITE, H::Center);
    hit.clicked()
}

fn source_icon(c: &Card, x: f32, y: f32, notice: &Completion) {
    c.circle(x, y, 9.0, theme::BTN);
    #[cfg(feature = "sdk-js")]
    if let Some(commands) = notice.icon.and_then(|path| crate::plugin_canvas::parse_path(path, 256).ok()) {
        crate::plugin_canvas_ui::draw_navigation_icon(&c.painter, c.rect(x - 7.0, y - 7.0, 14.0, 14.0), &commands, theme::WHITE);
        return;
    }
    let letter = notice.name.chars().find(|ch| ch.is_alphanumeric()).unwrap_or('·');
    c.centered_text(x, y, &letter.to_string(), 10.5, W::Bold, theme::WHITE, H::Center);
}

fn draw_markdown(ui: &mut egui::Ui, text: &str) {
    let mut code = false;
    for (index, line) in text.lines().enumerate() {
        if index == 128 {
            ui.label(crate::tr!("其余内容已省略", "Remaining content omitted"));
            break;
        }
        let line = line.trim_end();
        if line.trim_start().starts_with("```") {
            code = !code;
            continue;
        }
        if line.is_empty() {
            ui.add_space(4.0);
            continue;
        }
        let line = if code {
            egui::RichText::new(line).monospace().size(size::BODY)
        } else if let Some((prefix, title)) = line.split_once(' ').filter(|(prefix, _)| {
            (1..=6).contains(&prefix.len()) && prefix.bytes().all(|byte| byte == b'#')
        }) {
            let font = if prefix.len() < 3 { size::TITLE } else { size::BODY };
            egui::RichText::new(title).font(theme::font(font, W::Semibold))
        } else if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            egui::RichText::new(format!("•  {item}")).size(size::BODY)
        } else {
            egui::RichText::new(line).size(size::BODY)
        };
        ui.add(egui::Label::new(line.color(theme::WHITE)).wrap().selectable(false));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(source: &str, id: &str) -> Completion {
        Completion {
            source: source.into(),
            name: "示例助手".into(),
            id: id.into(),
            session: Some("session-1".into()),
            markdown: "# 私有回复".into(),
            title: None,
            icon: None,
            action_label: None,
            interaction: None,
            push_body: false,
        }
    }

    fn completion(id: &str) -> Event {
        Event::Completed(notice("example.agent", id))
    }

    #[test]
    fn plugin_notice_remains_unread_until_open_is_confirmed() {
        let _guard = crate::ui_tests::ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
        let ctx = egui::Context::default();
        let mut app = App::new(&ctx, Default::default());
        app.settings.notifications = true;
        app.receive_plugin_notice(completion("one"));
        app.receive_plugin_notice(completion("two"));
        app.tick_alerts();
        app.t += 5.0;
        app.tick_alerts();
        assert!(!matches!(&app.notice, Some(alert) if matches!(&alert.source, AlertSource::Plugin { id, .. } if id == "one")));
        assert_eq!(app.plugin_notice_ui.unread.len(), 2);

        let mut cmds = Vec::new();
        app.open_plugin_notice("example.agent", "one", &mut cmds);
        app.open_plugin_notice("example.agent", "one", &mut cmds);
        assert!(matches!(cmds.as_slice(), [Cmd::OpenPluginNotice { id, session, .. }] if id == "one" && session == "session-1"));
        app.receive_plugin_notice(Event::Opened { source: "example.agent".into(), id: "one".into(), ok: false });
        assert_eq!(app.plugin_notice_ui.unread.len(), 2);

        app.open_plugin_notice("example.agent", "one", &mut cmds);
        app.receive_plugin_notice(Event::Opened { source: "example.agent".into(), id: "one".into(), ok: true });
        assert_eq!(app.plugin_notice_ui.unread.len(), 1);
        assert_eq!(app.plugin_notice_ui.unread[0].id, "two");
    }

    #[test]
    fn plugin_notice_drops_private_content_when_preview_is_disabled() {
        let _guard = crate::ui_tests::ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
        let ctx = egui::Context::default();
        let mut app = App::new(&ctx, Default::default());
        app.settings.notifications = true;
        app.settings.notification_preview = true;
        app.receive_plugin_notice(completion("one"));
        app.show_plugin_notice_detail("example.agent", "one");
        assert!(app.plugin_notice_ui.unread.is_empty());
        assert_eq!(app.plugin_notice_ui.detail.as_ref().unwrap().markdown, "# 私有回复");

        app.settings.notification_preview = false;
        app.tick_plugin_notices(&ctx, &Env::default());
        app.receive_plugin_notice(completion("two"));
        assert!(app.plugin_notice_ui.detail.as_ref().unwrap().markdown.is_empty());
        assert!(app.plugin_notice_ui.unread[0].markdown.is_empty());
        assert!(app.history.iter().all(|alert| !alert.body.contains("私有回复")));
        app.remove_plugin_notice_source("example.agent");
        assert!(app.plugin_notice_ui.unread.is_empty());
        assert!(!app.plugin_notice_detail_open());
    }

    #[test]
    fn push_body_notices_stack_as_info_cards_below_the_island() {
        let _guard = crate::ui_tests::ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
        let ctx = egui::Context::default();
        let mut app = App::new(&ctx, Default::default());
        app.settings.notifications = true;
        app.settings.notification_preview = false;
        let mut pushed = notice("example.agent", "push-one");
        pushed.push_body = true;
        pushed.title = Some("需要你处理".into());
        app.receive_plugin_notice(Event::Completed(pushed));
        // 正文推送的提醒不进横幅队列、不展开岛、不占岛体：作为并排卡浮在岛下，显示标题和正文。
        assert!(!app.plugin_notice_detail_open());
        assert!(!app.open,"正文推送不能整块展开岛");
        assert!(app.plugin_notice_ui.unread.is_empty());
        assert!(app.alerts.is_empty());
        assert_eq!(app.plugin_notice_ui.info.len(), 1);
        assert_eq!(app.plugin_notice_ui.info[0].title.as_deref(), Some("需要你处理"));
        assert_eq!(app.plugin_notice_ui.info[0].markdown, "# 私有回复");
        app.tick_plugin_notices(&ctx, &Env::default());
        assert_eq!(app.plugin_notice_ui.info[0].markdown, "# 私有回复");

        // 同 id 幂等；多条并排追加；上限 4 张，超出收起最旧的。
        let mut again = notice("example.agent", "push-one");
        again.push_body = true;
        app.receive_plugin_notice(Event::Completed(again));
        assert_eq!(app.plugin_notice_ui.info.len(), 1);
        for index in 0..4 {
            let mut extra = notice("example.agent", &format!("push-extra-{index}"));
            extra.push_body = true;
            app.receive_plugin_notice(Event::Completed(extra));
        }
        assert_eq!(app.plugin_notice_ui.info.len(), 4);
        assert_eq!(app.plugin_notice_ui.info[0].id, "push-extra-0", "超出上限收起最旧的");

        // 普通提醒仍走横幅，预览关闭时内容隐藏。
        app.receive_plugin_notice(completion("push-two"));
        assert_eq!(app.plugin_notice_ui.unread.len(), 1);
        assert!(app.plugin_notice_ui.unread[0].markdown.is_empty());
        assert_eq!(app.alerts.len(), 1);

        // 关闭只收自己那张。
        app.close_plugin_card("example.agent", "push-extra-1");
        assert_eq!(app.plugin_notice_ui.info.len(), 3);
        assert!(app.plugin_notice_ui.info.iter().all(|card| card.id != "push-extra-1"));
    }

    #[test]
    fn detail_card_height_follows_the_body_and_caps_at_detail_height() {
        let _guard = crate::ui_tests::ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
        let ctx = egui::Context::default();
        // egui 在首次 run 前没有字体，先装上应用的三档字重再测量。
        crate::theme::load_fonts(&ctx);
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        let mut short = notice("example.agent", "short");
        short.push_body = true;
        short.markdown = "一行就够的短正文".into();
        let (short_w, short_h) = detail_card_size(&ctx, &short, false, false, true);
        assert_eq!((short_w, short_h), (BELOW_CARD_W, 91.0), "带会话按钮的一行正文用堆叠卡");

        let mut long = notice("example.agent", "long");
        long.push_body = true;
        long.markdown = (0..40).map(|i| format!("第 {i} 行内容，长正文应封顶并在卡内滚动")).collect::<Vec<_>>().join("\n");
        let (long_w, long_h) = detail_card_size(&ctx, &long, false, false, true);
        assert_eq!((long_w, long_h), (BELOW_CARD_W, 196.0), "长正文按 8 行封顶，卡内滚动");

        let mut empty = notice("example.agent", "empty");
        empty.push_body = true;
        empty.markdown = String::new();
        let (empty_w, empty_h) = detail_card_size(&ctx, &empty, false, false, true);
        assert_eq!((empty_w, empty_h), (BELOW_CARD_W, 91.0), "无正文按占位文案一行收紧");

        let mut bare = notice("example.agent", "bare");
        bare.push_body = true;
        bare.session = None;
        bare.markdown = "没有会话按钮的纯信息卡".into();
        let (bare_w, bare_h) = detail_card_size(&ctx, &bare, false, false, true);
        assert_eq!(bare_h, 44.0, "无按钮一行内容用单行通知条");
        assert!((320.0..=540.0).contains(&bare_w), "单行通知条宽度随内容：{bare_w}");

        let mut wide = notice("example.agent", "wide");
        wide.push_body = true;
        wide.session = None;
        wide.markdown = (0..10).map(|i| format!("第 {i} 行，超长正文放不进一行时回退堆叠卡")).collect::<Vec<_>>().join("\n");
        let (wide_w, wide_h) = detail_card_size(&ctx, &wide, false, false, true);
        assert_eq!((wide_w, wide_h), (BELOW_CARD_W, 169.0), "放不进一行回退无按钮堆叠卡，8 行封顶");
    }

    #[test]
    fn plugin_status_updates_in_place_and_actions_do_not_consume_it() {
        let _guard = crate::ui_tests::ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
        let ctx = egui::Context::default();
        let mut app = App::new(&ctx, Default::default());
        app.settings.notifications = true;
        app.settings.notification_preview = true;
        let source = "example.agent";
        let mut card = notice(source, "state-one");
        card.title = Some("正在处理".into());
        card.action_label = Some("打开详情".into());
        app.receive_plugin_notice(Event::StatusChanged { source: source.into(), card: Some(card.clone()) });
        assert_eq!(app.plugin_notice_ui.item_count(), 1);
        assert!(app.plugin_notice_ui.unread.is_empty());
        assert!(app.alerts.is_empty());

        app.show_plugin_notice_detail(source, "state-one");
        let mut cmds = Vec::new();
        app.open_plugin_notice(source, "state-one", &mut cmds);
        assert!(matches!(cmds.as_slice(), [Cmd::OpenPluginNotice { id, .. }] if id == "state-one"));
        card.title = Some("处理进度已更新".into());
        app.receive_plugin_notice(Event::StatusChanged { source: source.into(), card: Some(card.clone()) });
        assert_eq!(app.plugin_notice_ui.detail.as_ref().unwrap().title, card.title);
        app.receive_plugin_notice(Event::Opened { source: source.into(), id: card.id.clone(), ok: true });
        assert!(app.plugin_notice_detail_open());
        assert_eq!(app.plugin_notice_ui.item_count(), 1);

        app.settings.notification_preview = false;
        app.tick_plugin_notices(&ctx, &Env::default());
        let hidden = app.plugin_notice_ui.detail.as_ref().unwrap();
        assert_eq!(notice_title(hidden, true), "当前状态");
        assert_eq!(action_label(hidden, true), "执行操作");
        assert!(hidden.markdown.is_empty());
        app.open_plugin_notice(source, "state-one", &mut cmds);
        card.session = Some("session-2".into());
        app.receive_plugin_notice(Event::StatusChanged { source: source.into(), card: Some(card) });
        assert!(!app.plugin_notice_detail_open());
        assert!(app.plugin_notice_ui.opening.is_empty());
        app.receive_plugin_notice(Event::Opened { source: source.into(), id: "state-one".into(), ok: true });
        assert_eq!(app.plugin_notice_ui.item_count(), 1);

        app.show_plugin_notice_detail(source, "state-one");
        app.receive_plugin_notice(Event::StatusChanged { source: source.into(), card: None });
        assert!(!app.plugin_notice_detail_open());
        assert_eq!(app.plugin_notice_ui.item_count(), 0);
    }

    #[test]
    fn plugin_notice_source_cannot_evict_other_unread_or_builtin_alerts() {
        let _guard = crate::ui_tests::ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
        let ctx = egui::Context::default();
        let mut app = App::new(&ctx, Default::default());
        app.settings.notifications = true;
        for index in 0..7 {
            app.alert(format!("内置提醒 {index}"), "正文", 0, false);
        }
        app.receive_plugin_notice(Event::Completed(notice("example.quiet", "keep")));
        for index in 0..MAX_UNREAD + 1 {
            app.receive_plugin_notice(completion(&index.to_string()));
        }
        assert_eq!(app.plugin_notice_ui.unread.len(), MAX_UNREAD_PER_SOURCE + 1);
        assert!(app.plugin_notice_ui.unread.iter().any(|notice| notice.source == "example.quiet"));
        app.alert("最新内置提醒", "正文", 0, false);
        assert_eq!(app.alerts.len(), 8);
        assert!(app.alerts.iter().all(|alert| alert.source == AlertSource::Internal));
        assert_eq!(app.alerts.front().unwrap().title, "内置提醒 0");

        for index in 0..MAX_SOURCES - 2 {
            let source = format!("example.other-{index}");
            for id in 0..MAX_UNREAD_PER_SOURCE {
                app.receive_plugin_notice(Event::Completed(notice(&source, &id.to_string())));
            }
        }
        for index in 0..MAX_UNREAD_PER_SOURCE {
            app.receive_plugin_notice(Event::Completed(notice("example.quiet", &index.to_string())));
        }
        assert_eq!(app.plugin_notice_ui.unread.len(), MAX_UNREAD);
        for index in 0..MAX_SOURCES - 2 {
            let source = format!("example.other-{index}");
            assert_eq!(app.plugin_notice_ui.unread.iter().filter(|notice| notice.source == source).count(),
                MAX_UNREAD_PER_SOURCE);
        }
    }
}
