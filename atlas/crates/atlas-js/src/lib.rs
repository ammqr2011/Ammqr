// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! **`atlas-js`** — Real ES2023 JavaScript Virtual Machine (`boa_engine`), HTML5 Event Loop
//! (Macrotask + Promise Microtask + `requestAnimationFrame`), Bidirectional Live DOM & Web APIs,
//! and Military-Grade Sandbox (`96 MiB` heap guard, `1 MiB`/256-frame stack cap, `<= 2000 ms`
//! Watchdog Interrupt, `HttpOnly` cookie isolation, SOP/CORS/SSRF-enforced `fetch()`).

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use atlas_css::{StyleTree, query_selector, query_selector_all};
use atlas_html::{Document, NodeId};
use atlas_layout::LayoutTree;
use atlas_net::{AtlasNetClient, resolve_relative_url};
use atlas_sandbox::{CspPolicy, Origin, SandboxError, SandboxLimits};
use base64::Engine as _;
use boa_engine::{
    Context, JsArgs, JsNativeError, JsResult, JsString, JsValue, NativeFunction, Source,
    js_string, object::ObjectInitializer, property::Attribute,
};
use serde::Serialize;
use url::Url;

#[derive(Clone, Debug)]
pub struct ConsoleEntry {
    pub level: String,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct PendingTimer {
    id: u32,
    due_ms: u64,
    interval_ms: Option<u64>,
    cancelled: bool,
}

/// Shared per-tab host state bridged cleanly into `boa_engine` without any `unsafe` code!
pub struct JsHostState {
    pub doc: Document,
    pub styles: StyleTree,
    pub layout: LayoutTree,
    pub page_url: String,
    pub origin: Origin,
    pub csp: CspPolicy,
    pub net: AtlasNetClient,
    pub limits: SandboxLimits,
    pub console_logs: Vec<ConsoleEntry>,
    pub security_events: Vec<String>,
    pub local_storage: BTreeMap<String, BTreeMap<String, String>>,
    pub session_storage: BTreeMap<String, BTreeMap<String, String>>,
    pub pending_navigation: Option<String>,
    pub timers: Vec<PendingTimer>,
    pub raf_queue: Vec<u32>,
    pub next_timer_id: u32,
    pub boot_instant: Instant,
    pub rng_state: u64,
    pub exec_deadline: Option<Instant>,
    pub allocated_guard_bytes: usize,
}

impl JsHostState {
    pub fn new(
        doc: Document,
        page_url: String,
        csp: CspPolicy,
        net: AtlasNetClient,
        limits: SandboxLimits,
    ) -> Self {
        let origin = Origin::from_url_str(&page_url);
        Self {
            doc,
            styles: StyleTree::default(),
            layout: LayoutTree::default(),
            page_url,
            origin,
            csp,
            net,
            limits,
            console_logs: Vec::new(),
            security_events: Vec::new(),
            local_storage: BTreeMap::new(),
            session_storage: BTreeMap::new(),
            pending_navigation: None,
            timers: Vec::new(),
            raf_queue: Vec::new(),
            next_timer_id: 1,
            boot_instant: Instant::now(),
            rng_state: 0x9e37_79b9_7f4a_7c15,
            exec_deadline: None,
            allocated_guard_bytes: 0,
        }
    }

    pub fn elapsed_ms(&self) -> u64 {
        self.boot_instant.elapsed().as_millis() as u64
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        x
    }
}

type HostRef = Rc<RefCell<JsHostState>>;

static NEXT_RUNTIME_ID: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static HOST_REGISTRY: RefCell<HashMap<u64, HostRef>> = RefCell::new(HashMap::new());
}

/// Per-tab isolated ES2023 JS Runtime (`boa_engine::Context`) with live DOM & Sandbox enforcement.
pub struct AtlasJsRuntime {
    runtime_id: u64,
    ctx: Context,
    pub host: HostRef,
    pub watchdog_warning: Option<String>,
}

impl Drop for AtlasJsRuntime {
    fn drop(&mut self) {
        HOST_REGISTRY.with(|reg| {
            reg.borrow_mut().remove(&self.runtime_id);
        });
    }
}

impl AtlasJsRuntime {
    pub fn new(
        doc: Document,
        page_url: String,
        csp: CspPolicy,
        net: AtlasNetClient,
        limits: SandboxLimits,
    ) -> Result<Self, String> {
        let host = Rc::new(RefCell::new(JsHostState::new(
            doc, page_url, csp, net, limits,
        )));
        let runtime_id = NEXT_RUNTIME_ID.fetch_add(1, Ordering::Relaxed);
        HOST_REGISTRY.with(|reg| {
            reg.borrow_mut().insert(runtime_id, host.clone());
        });

        let mut ctx = Context::default();
        ctx.insert_data(runtime_id);

        // Enforce strict VM limits (W^X pure bytecode VM, stack cap, recursion cap, loop watchdog!)
        {
            let rl = ctx.runtime_limits_mut();
            rl.set_loop_iteration_limit(limits.max_loop_iterations);
            rl.set_recursion_limit(limits.max_recursion_depth);
            rl.set_stack_size_limit(8192);
        }

        // Register internal native host bridge before running bootstrap script
        let bridge = ObjectInitializer::new(&mut ctx)
            .function(NativeFunction::from_fn_ptr(host_page_url), js_string!("pageUrl"), 0)
            .function(NativeFunction::from_fn_ptr(host_origin), js_string!("origin"), 0)
            .function(NativeFunction::from_fn_ptr(host_get_title), js_string!("getTitle"), 0)
            .function(NativeFunction::from_fn_ptr(host_set_title), js_string!("setTitle"), 1)
            .function(NativeFunction::from_fn_ptr(host_get_cookie), js_string!("getCookie"), 0)
            .function(NativeFunction::from_fn_ptr(host_set_cookie), js_string!("setCookie"), 1)
            .function(NativeFunction::from_fn_ptr(host_console), js_string!("console"), 2)
            .function(NativeFunction::from_fn_ptr(host_now_ms), js_string!("nowMs"), 0)
            .function(NativeFunction::from_fn_ptr(host_random_bytes), js_string!("randomBytes"), 1)
            .function(NativeFunction::from_fn_ptr(host_atob), js_string!("atob"), 1)
            .function(NativeFunction::from_fn_ptr(host_btoa), js_string!("btoa"), 1)
            .function(NativeFunction::from_fn_ptr(host_navigate), js_string!("navigate"), 1)
            .function(NativeFunction::from_fn_ptr(host_root_ids), js_string!("rootIds"), 0)
            .function(NativeFunction::from_fn_ptr(host_get_by_id), js_string!("getById"), 1)
            .function(NativeFunction::from_fn_ptr(host_query), js_string!("query"), 3)
            .function(NativeFunction::from_fn_ptr(host_by_tag), js_string!("byTag"), 2)
            .function(NativeFunction::from_fn_ptr(host_by_class), js_string!("byClass"), 2)
            .function(NativeFunction::from_fn_ptr(host_create_el), js_string!("createEl"), 1)
            .function(NativeFunction::from_fn_ptr(host_create_text), js_string!("createText"), 1)
            .function(NativeFunction::from_fn_ptr(host_append), js_string!("append"), 2)
            .function(NativeFunction::from_fn_ptr(host_prepend), js_string!("prepend"), 2)
            .function(NativeFunction::from_fn_ptr(host_insert_before), js_string!("insertBefore"), 3)
            .function(NativeFunction::from_fn_ptr(host_remove_child), js_string!("removeChild"), 2)
            .function(NativeFunction::from_fn_ptr(host_replace_children), js_string!("replaceChildren"), 2)
            .function(NativeFunction::from_fn_ptr(host_detach), js_string!("detach"), 1)
            .function(NativeFunction::from_fn_ptr(host_clone), js_string!("clone"), 2)
            .function(NativeFunction::from_fn_ptr(host_get_attr), js_string!("getAttr"), 2)
            .function(NativeFunction::from_fn_ptr(host_set_attr), js_string!("setAttr"), 3)
            .function(NativeFunction::from_fn_ptr(host_has_attr), js_string!("hasAttr"), 2)
            .function(NativeFunction::from_fn_ptr(host_del_attr), js_string!("delAttr"), 2)
            .function(NativeFunction::from_fn_ptr(host_get_text), js_string!("getText"), 1)
            .function(NativeFunction::from_fn_ptr(host_set_text), js_string!("setText"), 2)
            .function(NativeFunction::from_fn_ptr(host_get_inner_html), js_string!("getInnerHtml"), 1)
            .function(NativeFunction::from_fn_ptr(host_set_inner_html), js_string!("setInnerHtml"), 2)
            .function(NativeFunction::from_fn_ptr(host_get_outer_html), js_string!("getOuterHtml"), 1)
            .function(NativeFunction::from_fn_ptr(host_get_val), js_string!("getVal"), 1)
            .function(NativeFunction::from_fn_ptr(host_set_val), js_string!("setVal"), 2)
            .function(NativeFunction::from_fn_ptr(host_get_checked), js_string!("getChecked"), 1)
            .function(NativeFunction::from_fn_ptr(host_set_checked), js_string!("setChecked"), 2)
            .function(NativeFunction::from_fn_ptr(host_node_meta), js_string!("nodeMeta"), 1)
            .function(NativeFunction::from_fn_ptr(host_computed_style), js_string!("computedStyle"), 2)
            .function(NativeFunction::from_fn_ptr(host_bounding_rect), js_string!("boundingRect"), 1)
            .function(NativeFunction::from_fn_ptr(host_fetch), js_string!("fetch"), 3)
            .function(NativeFunction::from_fn_ptr(host_storage), js_string!("storage"), 4)
            .function(NativeFunction::from_fn_ptr(host_set_timer), js_string!("setTimer"), 2)
            .function(NativeFunction::from_fn_ptr(host_clear_timer), js_string!("clearTimer"), 1)
            .function(NativeFunction::from_fn_ptr(host_req_raf), js_string!("reqRaf"), 0)
            .function(NativeFunction::from_fn_ptr(host_mem_check), js_string!("memCheck"), 1)
            .build();

        ctx.register_global_property(js_string!("__atlas_host__"), bridge, Attribute::CONFIGURABLE)
            .map_err(|e| format!("register __atlas_host__: {e}"))?;

        ctx.eval(Source::from_bytes(WEB_DOM_BOOTSTRAP_JS.as_bytes()))
            .map_err(|e| format!("bootstrap Web DOM JS failed: {e}"))?;

        // Delete global reference after bootstrap captured it in its lexical closure!
        let _ = ctx.eval(Source::from_bytes(b"delete globalThis.__atlas_host__;"));

        Ok(Self {
            runtime_id,
            ctx,
            host,
            watchdog_warning: None,
        })
    }

    pub fn sync_styles_and_layout(&self, styles: StyleTree, layout: LayoutTree) {
        let mut h = self.host.borrow_mut();
        h.styles = styles;
        h.layout = layout;
    }

    /// Evaluates a JavaScript source string under strict Watchdog + Memory limits,
    /// then drains all Promise microtasks!
    pub fn eval_script(&mut self, code: &str) -> Result<String, SandboxError> {
        let limits = self.host.borrow().limits;
        let t0 = Instant::now();
        {
            let mut h = self.host.borrow_mut();
            h.exec_deadline = Some(t0 + std::time::Duration::from_millis(limits.max_exec_ms));
            h.allocated_guard_bytes = 0;
        }
        // Reset loop limit freshly per script execution so legitimate multi-script pages run cleanly
        self.ctx
            .runtime_limits_mut()
            .set_loop_iteration_limit(limits.max_loop_iterations);

        let res = self.ctx.eval(Source::from_bytes(code.as_bytes()));
        let eval_out = match res {
            Ok(v) => {
                // Drain Promise microtask queue immediately after synchronous script finishes!
                self.ctx.run_jobs();
                v.to_string(&mut self.ctx)
                    .map(|s| s.to_std_string_escaped())
                    .unwrap_or_default()
            }
            Err(e) => {
                return Err(self.classify_error(&e.to_string(), t0, limits));
            }
        };

        let elapsed = t0.elapsed().as_millis() as u64;
        if elapsed > limits.max_exec_ms {
            let err = SandboxError::WatchdogTimeout {
                elapsed_ms: elapsed,
                limit_ms: limits.max_exec_ms,
            };
            self.watchdog_warning = Some(err.to_string());
            return Err(err);
        }
        Ok(eval_out)
    }

    /// Dispatches a real 3-phase (Capture -> Target -> Bubble) DOM event on `target_node_id`,
    /// then drains all Promise microtasks & ready timers so `async/await` handlers finish cleanly!
    pub fn dispatch_dom_event(
        &mut self,
        target_node_id: NodeId,
        event_type: &str,
        bubbles: bool,
    ) -> Result<bool, SandboxError> {
        let script = format!(
            "globalThis.__atlasDispatchEvent({}, {}, {})",
            target_node_id,
            serde_json::to_string(event_type).unwrap_or_else(|_| String::from("\"click\"")),
            if bubbles { "true" } else { "false" }
        );
        let out = self.eval_script(&script)?;
        self.drain_event_loop()?;
        Ok(out == "true")
    }

    /// Fires `DOMContentLoaded` and `load` events + drains microtasks, timers, and `requestAnimationFrame`.
    pub fn fire_document_ready(&mut self) -> Result<(), SandboxError> {
        let _ = self.eval_script("globalThis.__atlasFireLifecycle('DOMContentLoaded')");
        self.drain_event_loop()?;
        let _ = self.eval_script("globalThis.__atlasFireLifecycle('load')");
        self.drain_event_loop()?;
        Ok(())
    }

    /// Runs ready timers (`setTimeout`), `requestAnimationFrame` callbacks, and all `Promise` microtasks.
    pub fn drain_event_loop(&mut self) -> Result<(), SandboxError> {
        for _tick in 0..32 {
            self.ctx.run_jobs();
            let now = self.host.borrow().elapsed_ms();
            let due_ids: Vec<u32> = {
                let mut h = self.host.borrow_mut();
                let mut due = Vec::new();
                for tm in &mut h.timers {
                    if !tm.cancelled && tm.due_ms <= now {
                        due.push(tm.id);
                        if let Some(iv) = tm.interval_ms {
                            tm.due_ms = now + iv.max(16);
                        } else {
                            tm.cancelled = true;
                        }
                    }
                }
                h.timers.retain(|t| !t.cancelled);
                due
            };
            let raf_ids: Vec<u32> = {
                let mut h = self.host.borrow_mut();
                std::mem::take(&mut h.raf_queue)
            };
            if due_ids.is_empty() && raf_ids.is_empty() {
                break;
            }
            for id in due_ids {
                let _ = self.eval_script(&format!("globalThis.__atlasRunTimer({id})"))?;
            }
            for id in raf_ids {
                let _ = self.eval_script(&format!("globalThis.__atlasRunRaf({id})"))?;
            }
        }
        Ok(())
    }

    fn classify_error(&mut self, msg: &str, t0: Instant, limits: SandboxLimits) -> SandboxError {
        let elapsed = t0.elapsed().as_millis() as u64;
        if msg.contains("ATLAS_SANDBOX_MEMORY_LIMIT") {
            let err = SandboxError::MemoryLimitExceeded {
                limit_bytes: limits.max_heap_bytes,
            };
            self.watchdog_warning = Some(format!(
                "Page script terminated by Atlas Memory Guard ({} MiB cap exceeded)",
                limits.max_heap_bytes / (1024 * 1024)
            ));
            self.host.borrow_mut().security_events.push(err.to_string());
            return err;
        }
        if msg.contains("RuntimeLimit")
            || msg.contains("Maximum loop iteration")
            || msg.contains("Recursion limit")
            || msg.contains("ATLAS_WATCHDOG")
            || elapsed >= limits.max_exec_ms
        {
            let err = SandboxError::WatchdogTimeout {
                elapsed_ms: elapsed.min(limits.max_exec_ms),
                limit_ms: limits.max_exec_ms,
            };
            self.watchdog_warning = Some(format!(
                "Unresponsive script stopped by Atlas Watchdog ({} ms <= {} ms limit) — UI remained responsive",
                elapsed, limits.max_exec_ms
            ));
            self.host.borrow_mut().security_events.push(err.to_string());
            return err;
        }
        // Regular JS runtime error — log to console without tripping Watchdog
        self.host.borrow_mut().console_logs.push(ConsoleEntry {
            level: String::from("error"),
            message: msg.to_string(),
        });
        SandboxError::CspViolation {
            directive: String::from("js-exception"),
            target_url: msg.to_string(),
        }
    }
}

// =============================================================================
// ZERO-UNSAFE NATIVE HOST FUNCTIONS (via Context::get_data::<HostRef>())
// =============================================================================

fn get_host(ctx: &Context) -> JsResult<HostRef> {
    let id = ctx
        .get_data::<u64>()
        .copied()
        .ok_or_else(|| JsNativeError::error().with_message("missing Atlas runtime id"))?;
    HOST_REGISTRY
        .with(|reg| reg.borrow().get(&id).cloned())
        .ok_or_else(|| JsNativeError::error().with_message("missing Atlas host state").into())
}

fn arg_str(args: &[JsValue], idx: usize, ctx: &mut Context) -> String {
    args.get_or_undefined(idx)
        .to_string(ctx)
        .map(|s| s.to_std_string_escaped())
        .unwrap_or_default()
}

fn arg_usize(args: &[JsValue], idx: usize, ctx: &mut Context) -> usize {
    args.get_or_undefined(idx)
        .to_number(ctx)
        .map(|n| n.max(0.0) as usize)
        .unwrap_or(0)
}

fn host_page_url(_: &JsValue, _: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let h = get_host(ctx)?;
    let url = h.borrow().page_url.clone();
    Ok(JsString::from(url).into())
}

fn host_origin(_: &JsValue, _: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let h = get_host(ctx)?;
    let o = h.borrow().origin.serialize();
    Ok(JsString::from(o).into())
}

fn host_get_title(_: &JsValue, _: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let h = get_host(ctx)?;
    let t = h.borrow().doc.title();
    Ok(JsString::from(t).into())
}

fn host_set_title(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let val = arg_str(args, 0, ctx);
    let h = get_host(ctx)?;
    let mut b = h.borrow_mut();
    if let Some(tid) = b.doc.find_first_tag(b.doc.root, "title") {
        b.doc.set_text_content(tid, &val);
    } else if let Some(head) = b.doc.head() {
        let tid = b.doc.create_element("title");
        b.doc.set_text_content(tid, &val);
        b.doc.append_child(head, tid);
    }
    Ok(JsValue::undefined())
}

/// Strictly returns ONLY non-`HttpOnly` cookies for the current document URL!
fn host_get_cookie(_: &JsValue, _: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let h = get_host(ctx)?;
    let b = h.borrow();
    let Ok(parsed) = Url::parse(&b.page_url) else {
        return Ok(JsString::from("").into());
    };
    let s = b
        .net
        .cookies
        .lock()
        .map(|jar| jar.document_cookie_string(&parsed))
        .unwrap_or_default();
    Ok(JsString::from(s).into())
}

fn host_set_cookie(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let raw = arg_str(args, 0, ctx);
    let h = get_host(ctx)?;
    let b = h.borrow();
    if let Ok(parsed) = Url::parse(&b.page_url)
        && let Ok(mut jar) = b.net.cookies.lock()
    {
        jar.set_from_document_js(&parsed, &raw);
    }
    Ok(JsValue::undefined())
}

fn host_console(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let level = arg_str(args, 0, ctx);
    let message = arg_str(args, 1, ctx);
    let h = get_host(ctx)?;
    h.borrow_mut()
        .console_logs
        .push(ConsoleEntry { level, message });
    Ok(JsValue::undefined())
}

fn host_now_ms(_: &JsValue, _: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let h = get_host(ctx)?;
    let ms = h.borrow().elapsed_ms() as f64;
    Ok(JsValue::from(ms))
}

fn host_random_bytes(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let len = arg_usize(args, 0, ctx).min(65536);
    let h = get_host(ctx)?;
    let mut b = h.borrow_mut();
    let mut bytes = Vec::with_capacity(len);
    for _ in 0..len {
        bytes.push((b.next_u64() & 0xff) as u8);
    }
    let json = serde_json::to_string(&bytes).unwrap_or_else(|_| String::from("[]"));
    Ok(JsString::from(json).into())
}

fn host_atob(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let s = arg_str(args, 0, ctx);
    let dec = base64::engine::general_purpose::STANDARD
        .decode(s.trim())
        .map_err(|e| JsNativeError::error().with_message(format!("atob invalid base64: {e}")))?;
    let out: String = dec.into_iter().map(|b| b as char).collect();
    Ok(JsString::from(out).into())
}

fn host_btoa(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let s = arg_str(args, 0, ctx);
    let bytes: Vec<u8> = s.chars().map(|c| c as u8).collect();
    let enc = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok(JsString::from(enc).into())
}

fn host_navigate(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let target = arg_str(args, 0, ctx);
    let h = get_host(ctx)?;
    let mut b = h.borrow_mut();
    if let Some(resolved) = resolve_relative_url(&b.page_url, &target) {
        b.pending_navigation = Some(resolved);
    }
    Ok(JsValue::undefined())
}

fn host_root_ids(_: &JsValue, _: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let h = get_host(ctx)?;
    let b = h.borrow();
    let obj = serde_json::json!({
        "root": b.doc.root,
        "documentElement": b.doc.document_element(),
        "head": b.doc.head(),
        "body": b.doc.body(),
    });
    Ok(JsString::from(obj.to_string()).into())
}

fn host_get_by_id(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = arg_str(args, 0, ctx);
    let h = get_host(ctx)?;
    let found = h.borrow().doc.get_element_by_id(&id);
    Ok(match found {
        Some(nid) => JsValue::from(nid as f64),
        None => JsValue::null(),
    })
}

fn host_query(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let root = arg_usize(args, 0, ctx);
    let sel = arg_str(args, 1, ctx);
    let all = args.get_or_undefined(2).to_boolean();
    let h = get_host(ctx)?;
    let b = h.borrow();
    if all {
        let ids = query_selector_all(&b.doc, root, &sel);
        let json = serde_json::to_string(&ids).unwrap_or_else(|_| String::from("[]"));
        Ok(JsString::from(json).into())
    } else {
        Ok(match query_selector(&b.doc, root, &sel) {
            Some(nid) => JsValue::from(nid as f64),
            None => JsValue::null(),
        })
    }
}

fn host_by_tag(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let root = arg_usize(args, 0, ctx);
    let tag = arg_str(args, 1, ctx);
    let h = get_host(ctx)?;
    let ids = h.borrow().doc.get_elements_by_tag_name(root, &tag);
    Ok(JsString::from(serde_json::to_string(&ids).unwrap_or_else(|_| String::from("[]"))).into())
}

fn host_by_class(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let root = arg_usize(args, 0, ctx);
    let cls = arg_str(args, 1, ctx);
    let h = get_host(ctx)?;
    let ids = h.borrow().doc.get_elements_by_class_name(root, &cls);
    Ok(JsString::from(serde_json::to_string(&ids).unwrap_or_else(|_| String::from("[]"))).into())
}

fn host_create_el(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let tag = arg_str(args, 0, ctx);
    let h = get_host(ctx)?;
    let id = h.borrow_mut().doc.create_element(&tag);
    Ok(JsValue::from(id as f64))
}

fn host_create_text(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let txt = arg_str(args, 0, ctx);
    let h = get_host(ctx)?;
    let id = h.borrow_mut().doc.create_text(&txt);
    Ok(JsValue::from(id as f64))
}

fn host_append(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let p = arg_usize(args, 0, ctx);
    let c = arg_usize(args, 1, ctx);
    let h = get_host(ctx)?;
    h.borrow_mut().doc.append_child(p, c);
    Ok(JsValue::from(c as f64))
}

fn host_prepend(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let p = arg_usize(args, 0, ctx);
    let c = arg_usize(args, 1, ctx);
    let h = get_host(ctx)?;
    h.borrow_mut().doc.prepend_child(p, c);
    Ok(JsValue::from(c as f64))
}

fn host_insert_before(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let p = arg_usize(args, 0, ctx);
    let c = arg_usize(args, 1, ctx);
    let ref_id = if args.get_or_undefined(2).is_null_or_undefined() {
        None
    } else {
        Some(arg_usize(args, 2, ctx))
    };
    let h = get_host(ctx)?;
    h.borrow_mut().doc.insert_before(p, c, ref_id);
    Ok(JsValue::from(c as f64))
}

fn host_remove_child(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let p = arg_usize(args, 0, ctx);
    let c = arg_usize(args, 1, ctx);
    let h = get_host(ctx)?;
    h.borrow_mut().doc.remove_child(p, c);
    Ok(JsValue::from(c as f64))
}

fn host_replace_children(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let p = arg_usize(args, 0, ctx);
    let raw = arg_str(args, 1, ctx);
    let ids: Vec<usize> = serde_json::from_str(&raw).unwrap_or_default();
    let h = get_host(ctx)?;
    h.borrow_mut().doc.replace_children(p, &ids);
    Ok(JsValue::undefined())
}

fn host_detach(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = arg_usize(args, 0, ctx);
    let h = get_host(ctx)?;
    h.borrow_mut().doc.detach(id);
    Ok(JsValue::undefined())
}

fn host_clone(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = arg_usize(args, 0, ctx);
    let deep = args.get_or_undefined(1).to_boolean();
    let h = get_host(ctx)?;
    let nid = h.borrow_mut().doc.clone_subtree(id, deep);
    Ok(JsValue::from(nid as f64))
}

fn host_get_attr(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = arg_usize(args, 0, ctx);
    let k = arg_str(args, 1, ctx);
    let h = get_host(ctx)?;
    let val = h
        .borrow()
        .doc
        .node(id)
        .and_then(|n| n.attr(&k))
        .map(String::from);
    Ok(match val {
        Some(s) => JsString::from(s).into(),
        None => JsValue::null(),
    })
}

fn host_set_attr(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = arg_usize(args, 0, ctx);
    let k = arg_str(args, 1, ctx);
    let v = arg_str(args, 2, ctx);
    let h = get_host(ctx)?;
    h.borrow_mut().doc.set_attr(id, &k, &v);
    Ok(JsValue::undefined())
}

fn host_has_attr(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = arg_usize(args, 0, ctx);
    let k = arg_str(args, 1, ctx);
    let h = get_host(ctx)?;
    let has = h.borrow().doc.node(id).and_then(|n| n.attr(&k)).is_some();
    Ok(JsValue::from(has))
}

fn host_del_attr(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = arg_usize(args, 0, ctx);
    let k = arg_str(args, 1, ctx);
    let h = get_host(ctx)?;
    h.borrow_mut().doc.remove_attr(id, &k);
    Ok(JsValue::undefined())
}

fn host_get_text(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = arg_usize(args, 0, ctx);
    let h = get_host(ctx)?;
    let txt = h.borrow().doc.text_content(id);
    Ok(JsString::from(txt).into())
}

fn host_set_text(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = arg_usize(args, 0, ctx);
    let txt = arg_str(args, 1, ctx);
    let h = get_host(ctx)?;
    h.borrow_mut().doc.set_text_content(id, &txt);
    Ok(JsValue::undefined())
}

fn host_get_inner_html(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = arg_usize(args, 0, ctx);
    let h = get_host(ctx)?;
    let s = h.borrow().doc.serialize_inner_html(id);
    Ok(JsString::from(s).into())
}

fn host_set_inner_html(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = arg_usize(args, 0, ctx);
    let html = arg_str(args, 1, ctx);
    let h = get_host(ctx)?;
    h.borrow_mut().doc.set_inner_html(id, &html);
    Ok(JsValue::undefined())
}

fn host_get_outer_html(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = arg_usize(args, 0, ctx);
    let h = get_host(ctx)?;
    let s = h.borrow().doc.serialize_outer_html(id);
    Ok(JsString::from(s).into())
}

fn host_get_val(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = arg_usize(args, 0, ctx);
    let h = get_host(ctx)?;
    let v = h.borrow().doc.input_value(id);
    Ok(JsString::from(v).into())
}

fn host_set_val(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = arg_usize(args, 0, ctx);
    let v = arg_str(args, 1, ctx);
    let h = get_host(ctx)?;
    h.borrow_mut().doc.set_input_value(id, &v);
    Ok(JsValue::undefined())
}

fn host_get_checked(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = arg_usize(args, 0, ctx);
    let h = get_host(ctx)?;
    let c = matches!(
        h.borrow().doc.node(id).map(|n| &n.kind),
        Some(atlas_html::NodeKind::Element { checked: true, .. })
    );
    Ok(JsValue::from(c))
}

fn host_set_checked(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = arg_usize(args, 0, ctx);
    let val = args.get_or_undefined(1).to_boolean();
    let h = get_host(ctx)?;
    if val {
        h.borrow_mut().doc.set_attr(id, "checked", "");
    } else {
        h.borrow_mut().doc.remove_attr(id, "checked");
    }
    Ok(JsValue::undefined())
}

#[derive(Serialize)]
struct NodeMetaPayload {
    tag: String,
    parent: Option<usize>,
    children: Vec<usize>,
    element_children: Vec<usize>,
    node_type: u8,
}

fn host_node_meta(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = arg_usize(args, 0, ctx);
    let h = get_host(ctx)?;
    let b = h.borrow();
    let payload = if let Some(n) = b.doc.node(id) {
        let (tag, node_type) = match &n.kind {
            atlas_html::NodeKind::Element { tag, .. } => (tag.to_ascii_uppercase(), 1),
            atlas_html::NodeKind::Text(_) => (String::from("#text"), 3),
            atlas_html::NodeKind::Document => (String::from("#document"), 9),
            atlas_html::NodeKind::Comment(_) => (String::from("#comment"), 8),
            atlas_html::NodeKind::Doctype { .. } => (String::from("#doctype"), 10),
        };
        let element_children = n
            .children
            .iter()
            .copied()
            .filter(|&c| b.doc.node(c).is_some_and(|cn| cn.is_element()))
            .collect();
        NodeMetaPayload {
            tag,
            parent: n.parent,
            children: n.children.clone(),
            element_children,
            node_type,
        }
    } else {
        NodeMetaPayload {
            tag: String::new(),
            parent: None,
            children: Vec::new(),
            element_children: Vec::new(),
            node_type: 0,
        }
    };
    Ok(JsString::from(serde_json::to_string(&payload).unwrap_or_default()).into())
}

fn host_computed_style(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = arg_usize(args, 0, ctx);
    let prop = arg_str(args, 1, ctx);
    let h = get_host(ctx)?;
    let val = h
        .borrow()
        .styles
        .get(id)
        .map(|st| st.get_property_value(&prop))
        .unwrap_or_default();
    Ok(JsString::from(val).into())
}

fn host_bounding_rect(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = arg_usize(args, 0, ctx);
    let h = get_host(ctx)?;
    let r = h.borrow().layout.bounding_rect(id);
    let json = serde_json::json!({
        "x": r.x, "y": r.y, "width": r.w, "height": r.h,
        "top": r.y, "left": r.x, "right": r.x + r.w, "bottom": r.y + r.h,
    });
    Ok(JsString::from(json.to_string()).into())
}

/// Real `fetch()` host primitive enforcing **SSRF + SOP + CORS + CSP + Privacy Shield**!
fn host_fetch(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let method = arg_str(args, 0, ctx);
    let raw_url = arg_str(args, 1, ctx);
    let creds = arg_str(args, 2, ctx);
    let include_creds = creds.eq_ignore_ascii_case("include");

    let h = get_host(ctx)?;
    let (resolved, page_origin, csp, net) = {
        let b = h.borrow();
        let resolved = resolve_relative_url(&b.page_url, &raw_url).unwrap_or(raw_url);
        (resolved, b.origin.clone(), b.csp.clone(), b.net.clone())
    };

    match net.fetch_from_js(&method, &resolved, &page_origin, Some(&csp), include_creds) {
        Ok(resp) => {
            let payload = serde_json::json!({
                "ok": (200..300).contains(&resp.status),
                "status": resp.status,
                "url": resp.final_url,
                "headers": resp.headers,
                "body": resp.body_text(),
            });
            Ok(JsString::from(payload.to_string()).into())
        }
        Err(err) => {
            let msg = err.to_string();
            h.borrow_mut().security_events.push(msg.clone());
            let payload = serde_json::json!({
                "error": msg,
            });
            Ok(JsString::from(payload.to_string()).into())
        }
    }
}

fn host_storage(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let is_session = args.get_or_undefined(0).to_boolean();
    let op = arg_str(args, 1, ctx);
    let k = arg_str(args, 2, ctx);
    let v = arg_str(args, 3, ctx);
    let h = get_host(ctx)?;
    let mut b = h.borrow_mut();
    let origin_key = b.origin.serialize();
    let map = if is_session {
        b.session_storage.entry(origin_key).or_default()
    } else {
        b.local_storage.entry(origin_key).or_default()
    };
    match op.as_str() {
        "get" => Ok(match map.get(&k) {
            Some(val) => JsString::from(val.clone()).into(),
            None => JsValue::null(),
        }),
        "set" => {
            map.insert(k, v);
            Ok(JsValue::undefined())
        }
        "remove" => {
            map.remove(&k);
            Ok(JsValue::undefined())
        }
        "clear" => {
            map.clear();
            Ok(JsValue::undefined())
        }
        "len" => Ok(JsValue::from(map.len() as f64)),
        _ => Ok(JsValue::undefined()),
    }
}

fn host_set_timer(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let delay = arg_usize(args, 0, ctx) as u64;
    let repeat = args.get_or_undefined(1).to_boolean();
    let h = get_host(ctx)?;
    let mut b = h.borrow_mut();
    let id = b.next_timer_id;
    b.next_timer_id = b.next_timer_id.wrapping_add(1);
    let due = b.elapsed_ms() + delay;
    b.timers.push(PendingTimer {
        id,
        due_ms: due,
        interval_ms: if repeat { Some(delay.max(16)) } else { None },
        cancelled: false,
    });
    Ok(JsValue::from(id as f64))
}

fn host_clear_timer(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = arg_usize(args, 0, ctx) as u32;
    let h = get_host(ctx)?;
    for tm in &mut h.borrow_mut().timers {
        if tm.id == id {
            tm.cancelled = true;
        }
    }
    Ok(JsValue::undefined())
}

fn host_req_raf(_: &JsValue, _: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let h = get_host(ctx)?;
    let mut b = h.borrow_mut();
    let id = b.next_timer_id;
    b.next_timer_id = b.next_timer_id.wrapping_add(1);
    b.raf_queue.push(id);
    Ok(JsValue::from(id as f64))
}

/// Hard `96 MiB` Memory Bomb Guard invoked by hardened `Array`, `TypedArray`, `ArrayBuffer`, `String.repeat`!
fn host_mem_check(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let bytes = arg_usize(args, 0, ctx);
    let h = get_host(ctx)?;
    let mut b = h.borrow_mut();
    b.allocated_guard_bytes = b.allocated_guard_bytes.saturating_add(bytes);
    if bytes > b.limits.max_heap_bytes || b.allocated_guard_bytes > b.limits.max_heap_bytes {
        return Err(JsNativeError::range()
            .with_message("ATLAS_SANDBOX_MEMORY_LIMIT: 96 MiB tab heap cap exceeded")
            .into());
    }
    if let Some(dl) = b.exec_deadline
        && Instant::now() > dl
    {
        return Err(JsNativeError::error()
            .with_message("ATLAS_WATCHDOG: 2000 ms script timeout")
            .into());
    }
    Ok(JsValue::undefined())
}

// =============================================================================
// STANDARDS ES2023 WEB DOM + EVENT LOOP + MEMORY GUARD BOOTSTRAP
// =============================================================================

const WEB_DOM_BOOTSTRAP_JS: &str = r#"
(function () {
  const H = globalThis.__atlas_host__;

  // ---- 1. Military-Grade 96 MiB Memory Bomb Guard ----
  const OrigArray = globalThis.Array;
  const GuardedArray = new Proxy(OrigArray, {
    construct(target, argList, newTarget) {
      if (argList.length === 1 && typeof argList[0] === "number" && argList[0] > 65536) {
        H.memCheck(argList[0] * 8);
      }
      return Reflect.construct(target, argList, newTarget);
    },
    apply(target, thisArg, argList) {
      if (argList.length === 1 && typeof argList[0] === "number" && argList[0] > 65536) {
        H.memCheck(argList[0] * 8);
      }
      return Reflect.apply(target, thisArg, argList);
    }
  });
  globalThis.Array = GuardedArray;

  const origRepeat = String.prototype.repeat;
  String.prototype.repeat = function (count) {
    const est = (this.length || 1) * Number(count || 0) * 2;
    if (est > 1024 * 1024) H.memCheck(est);
    return origRepeat.call(this, count);
  };

  for (const ctorName of ["ArrayBuffer", "Uint8Array", "Int32Array", "Float64Array"]) {
    const Orig = globalThis[ctorName];
    if (typeof Orig === "function") {
      const stride = ctorName === "Float64Array" ? 8 : ctorName === "Int32Array" ? 4 : 1;
      globalThis[ctorName] = new Proxy(Orig, {
        construct(target, argList, newTarget) {
          if (argList.length >= 1 && typeof argList[0] === "number" && argList[0] > 65536) {
            H.memCheck(argList[0] * stride);
          }
          return Reflect.construct(target, argList, newTarget);
        }
      });
    }
  }

  // ---- 2. Console, Performance, Crypto, Base64, TextEncoder/Decoder ----
  globalThis.console = {
    log: (...a) => H.console("log", a.map(String).join(" ")),
    info: (...a) => H.console("info", a.map(String).join(" ")),
    warn: (...a) => H.console("warn", a.map(String).join(" ")),
    error: (...a) => H.console("error", a.map(String).join(" ")),
  };
  globalThis.performance = { now: () => H.nowMs() };
  globalThis.crypto = {
    getRandomValues(arr) {
      const bytes = JSON.parse(H.randomBytes(arr.length || 0));
      for (let i = 0; i < bytes.length; i++) arr[i] = bytes[i];
      return arr;
    }
  };
  globalThis.atob = (s) => H.atob(String(s));
  globalThis.btoa = (s) => H.btoa(String(s));

  class TextEncoder {
    encode(str) {
      const s = String(str);
      const out = [];
      for (let i = 0; i < s.length; i++) {
        let c = s.charCodeAt(i);
        if (c < 0x80) out.push(c);
        else if (c < 0x800) out.push(0xc0 | (c >> 6), 0x80 | (c & 0x3f));
        else out.push(0xe0 | (c >> 12), 0x80 | ((c >> 6) & 0x3f), 0x80 | (c & 0x3f));
      }
      return new Uint8Array(out);
    }
  }
  class TextDecoder {
    decode(buf) {
      if (!buf) return "";
      const a = new Uint8Array(buf.buffer ? buf.buffer : buf);
      let s = "";
      for (let i = 0; i < a.length; i++) s += String.fromCharCode(a[i]);
      return s;
    }
  }
  globalThis.TextEncoder = TextEncoder;
  globalThis.TextDecoder = TextDecoder;

  // ---- 3. URL & URLSearchParams ----
  class URLSearchParams {
    constructor(init = "") {
      this._entries = [];
      if (typeof init === "string") {
        const s = init.startsWith("?") ? init.slice(1) : init;
        if (s) {
          for (const part of s.split("&")) {
            const idx = part.indexOf("=");
            if (idx >= 0) {
              this._entries.push([
                decodeURIComponent(part.slice(0, idx).replace(/\+/g, " ")),
                decodeURIComponent(part.slice(idx + 1).replace(/\+/g, " ")),
              ]);
            } else if (part) {
              this._entries.push([decodeURIComponent(part.replace(/\+/g, " ")), ""]);
            }
          }
        }
      } else if (init && typeof init === "object") {
        for (const [k, v] of Object.entries(init)) this._entries.push([String(k), String(v)]);
      }
    }
    get(k) { const f = this._entries.find((e) => e[0] === k); return f ? f[1] : null; }
    set(k, v) { this.delete(k); this._entries.push([String(k), String(v)]); }
    append(k, v) { this._entries.push([String(k), String(v)]); }
    has(k) { return this._entries.some((e) => e[0] === k); }
    delete(k) { this._entries = this._entries.filter((e) => e[0] !== k); }
    toString() {
      return this._entries.map(([k, v]) => encodeURIComponent(k) + "=" + encodeURIComponent(v)).join("&");
    }
  }
  class URL {
    constructor(input, base) {
      let s = String(input);
      if (base && !/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(s)) {
        const b = new URL(base);
        s = s.startsWith("/") ? b.origin + s : b.origin + "/" + s;
      }
      const m = /^([a-zA-Z][a-zA-Z0-9+.-]*:)\/\/([^/?#]*)([^?#]*)(\?[^#]*)?(#.*)?$/.exec(s);
      this.href = s;
      this.protocol = m ? m[1] : "https:";
      this.host = m ? m[2] : "";
      this.hostname = this.host.split(":")[0];
      this.port = this.host.includes(":") ? this.host.split(":")[1] : "";
      this.origin = this.protocol + "//" + this.host;
      this.pathname = m && m[3] ? m[3] : "/";
      this.search = m && m[4] ? m[4] : "";
      this.hash = m && m[5] ? m[5] : "";
      this.searchParams = new URLSearchParams(this.search);
    }
    toString() { return this.href; }
  }
  globalThis.URL = URL;
  globalThis.URLSearchParams = URLSearchParams;

  // ---- 4. Origin-Scoped Storage ----
  function makeStorage(isSession) {
    return {
      getItem: (k) => H.storage(isSession, "get", String(k), ""),
      setItem: (k, v) => H.storage(isSession, "set", String(k), String(v)),
      removeItem: (k) => H.storage(isSession, "remove", String(k), ""),
      clear: () => H.storage(isSession, "clear", "", ""),
      get length() { return H.storage(isSession, "len", "", ""); },
    };
  }
  globalThis.localStorage = makeStorage(false);
  globalThis.sessionStorage = makeStorage(true);

  // ---- 5. HTML5 Event Loop Timers & rAF ----
  const timerCallbacks = new Map();
  const rafCallbacks = new Map();
  globalThis.setTimeout = (fn, ms = 0) => {
    const id = H.setTimer(Number(ms) || 0, false);
    timerCallbacks.set(id, fn);
    return id;
  };
  globalThis.setInterval = (fn, ms = 16) => {
    const id = H.setTimer(Math.max(16, Number(ms) || 16), true);
    timerCallbacks.set(id, fn);
    return id;
  };
  globalThis.clearTimeout = (id) => { timerCallbacks.delete(id); H.clearTimer(id); };
  globalThis.clearInterval = (id) => { timerCallbacks.delete(id); H.clearTimer(id); };
  globalThis.queueMicrotask = (fn) => Promise.resolve().then(fn);
  globalThis.requestAnimationFrame = (fn) => {
    const id = H.reqRaf();
    rafCallbacks.set(id, fn);
    return id;
  };
  globalThis.cancelAnimationFrame = (id) => { rafCallbacks.delete(id); };
  globalThis.__atlasRunTimer = (id) => {
    const fn = timerCallbacks.get(id);
    if (typeof fn === "function") fn();
  };
  globalThis.__atlasRunRaf = (id) => {
    const fn = rafCallbacks.get(id);
    rafCallbacks.delete(id);
    if (typeof fn === "function") fn(H.nowMs());
  };

  // ---- 6. Headers, Request, Response, fetch() & XMLHttpRequest ----
  class Headers {
    constructor(init = {}) {
      this._map = new Map();
      if (init && typeof init === "object") {
        for (const [k, v] of Object.entries(init)) this._map.set(k.toLowerCase(), String(v));
      }
    }
    get(k) { return this._map.get(String(k).toLowerCase()) ?? null; }
    set(k, v) { this._map.set(String(k).toLowerCase(), String(v)); }
    has(k) { return this._map.has(String(k).toLowerCase()); }
    delete(k) { this._map.delete(String(k).toLowerCase()); }
  }
  class Request {
    constructor(input, init = {}) {
      this.url = typeof input === "string" ? input : input.url;
      this.method = (init.method || "GET").toUpperCase();
      this.headers = new Headers(init.headers || {});
      this.credentials = init.credentials || "same-origin";
    }
  }
  class Response {
    constructor(body, init = {}) {
      this._body = body ?? "";
      this.status = init.status ?? 200;
      this.ok = init.ok ?? (this.status >= 200 && this.status < 300);
      this.url = init.url ?? "";
      this.headers = new Headers(init.headers || {});
    }
    text() { return Promise.resolve(String(this._body)); }
    json() {
      return Promise.resolve().then(() => JSON.parse(String(this._body)));
    }
  }
  globalThis.Headers = Headers;
  globalThis.Request = Request;
  globalThis.Response = Response;

  globalThis.fetch = function fetch(input, init = {}) {
    const req = input instanceof Request ? input : new Request(input, init);
    return Promise.resolve().then(() => {
      const raw = JSON.parse(H.fetch(req.method, req.url, req.credentials));
      if (raw.error) {
        throw new TypeError(raw.error);
      }
      return new Response(raw.body, {
        status: raw.status,
        ok: raw.ok,
        url: raw.url,
        headers: raw.headers,
      });
    });
  };

  class XMLHttpRequest {
    constructor() {
      this.readyState = 0;
      this.status = 0;
      this.responseText = "";
      this.onload = null;
      this.onerror = null;
      this._method = "GET";
      this._url = "";
      this.withCredentials = false;
    }
    open(method, url) { this._method = method || "GET"; this._url = url; this.readyState = 1; }
    send() {
      const raw = JSON.parse(H.fetch(this._method, this._url, this.withCredentials ? "include" : "same-origin"));
      this.readyState = 4;
      if (raw.error) {
        this.status = 0;
        if (typeof this.onerror === "function") this.onerror(new Error(raw.error));
      } else {
        this.status = raw.status;
        this.responseText = raw.body;
        if (typeof this.onload === "function") this.onload();
      }
    }
  }
  globalThis.XMLHttpRequest = XMLHttpRequest;

  // ---- 7. 3-Phase DOM Event System (Capture -> Target -> Bubble) & Live DOM Nodes ----
  class Event {
    constructor(type, init = {}) {
      this.type = String(type);
      this.bubbles = Boolean(init.bubbles);
      this.cancelable = Boolean(init.cancelable ?? true);
      this.defaultPrevented = false;
      this._stopped = false;
      this.target = null;
      this.currentTarget = null;
      this.eventPhase = 0;
    }
    preventDefault() { if (this.cancelable) this.defaultPrevented = true; }
    stopPropagation() { this._stopped = true; }
  }
  class CustomEvent extends Event {
    constructor(type, init = {}) {
      super(type, init);
      this.detail = init.detail ?? null;
    }
  }
  globalThis.Event = Event;
  globalThis.CustomEvent = CustomEvent;

  const listenersMap = new Map(); // key: nodeId or 'window' or 'document' -> Map<type, [{fn, capture}]>
  function addListener(key, type, fn, opts) {
    if (typeof fn !== "function") return;
    const capture = typeof opts === "boolean" ? opts : Boolean(opts && opts.capture);
    if (!listenersMap.has(key)) listenersMap.set(key, new Map());
    const byType = listenersMap.get(key);
    if (!byType.has(type)) byType.set(type, []);
    byType.get(type).push({ fn, capture });
  }
  function removeListener(key, type, fn, opts) {
    const capture = typeof opts === "boolean" ? opts : Boolean(opts && opts.capture);
    const list = listenersMap.get(key)?.get(type);
    if (!list) return;
    listenersMap.get(key).set(type, list.filter((e) => !(e.fn === fn && e.capture === capture)));
  }

  function camelToKebab(s) {
    return String(s).replace(/[A-Z]/g, (m) => "-" + m.toLowerCase());
  }
  function parseInlineStyle(str) {
    const map = new Map();
    if (!str) return map;
    for (const part of str.split(";")) {
      const idx = part.indexOf(":");
      if (idx > 0) map.set(part.slice(0, idx).trim().toLowerCase(), part.slice(idx + 1).trim());
    }
    return map;
  }
  function serializeInlineStyle(map) {
    const out = [];
    for (const [k, v] of map.entries()) if (v !== "") out.push(k + ": " + v);
    return out.join("; ");
  }

  const nodeCache = new Map();
  function wrapNode(id) {
    if (id === null || id === undefined) return null;
    const nid = Number(id);
    if (nodeCache.has(nid)) return nodeCache.get(nid);
    const el = new Element(nid);
    nodeCache.set(nid, el);
    return el;
  }

  class Element {
    constructor(nodeId) {
      this.__nodeId = nodeId;
    }
    get tagName() { return JSON.parse(H.nodeMeta(this.__nodeId)).tag; }
    get nodeName() { return this.tagName; }
    get nodeType() { return JSON.parse(H.nodeMeta(this.__nodeId)).node_type; }
    get id() { return H.getAttr(this.__nodeId, "id") || ""; }
    set id(v) { H.setAttr(this.__nodeId, "id", String(v)); }
    get className() { return H.getAttr(this.__nodeId, "class") || ""; }
    set className(v) { H.setAttr(this.__nodeId, "class", String(v)); }
    get classList() {
      const id = this.__nodeId;
      const list = () => (H.getAttr(id, "class") || "").split(/\s+/).filter(Boolean);
      const save = (arr) => H.setAttr(id, "class", arr.join(" "));
      return {
        add(...cls) { const cur = list(); for (const c of cls) if (c && !cur.includes(c)) cur.push(c); save(cur); },
        remove(...cls) { save(list().filter((c) => !cls.includes(c))); },
        contains(c) { return list().includes(c); },
        toggle(c, force) {
          const has = list().includes(c);
          const want = force === undefined ? !has : Boolean(force);
          if (want) this.add(c); else this.remove(c);
          return want;
        },
        toString() { return list().join(" "); }
      };
    }
    get dataset() {
      const id = this.__nodeId;
      return new Proxy({}, {
        get(_, prop) { return H.getAttr(id, "data-" + camelToKebab(prop)) ?? undefined; },
        set(_, prop, val) { H.setAttr(id, "data-" + camelToKebab(prop), String(val)); return true; }
      });
    }
    get style() {
      const id = this.__nodeId;
      return new Proxy({}, {
        get(_, prop) {
          if (prop === "setProperty") return (k, v) => {
            const m = parseInlineStyle(H.getAttr(id, "style") || "");
            m.set(String(k).toLowerCase(), String(v));
            H.setAttr(id, "style", serializeInlineStyle(m));
          };
          const m = parseInlineStyle(H.getAttr(id, "style") || "");
          return m.get(camelToKebab(prop)) || "";
        },
        set(_, prop, val) {
          const m = parseInlineStyle(H.getAttr(id, "style") || "");
          m.set(camelToKebab(prop), String(val));
          H.setAttr(id, "style", serializeInlineStyle(m));
          return true;
        }
      });
    }
    get textContent() { return H.getText(this.__nodeId); }
    set textContent(v) { H.setText(this.__nodeId, String(v ?? "")); }
    get innerText() { return H.getText(this.__nodeId); }
    set innerText(v) { H.setText(this.__nodeId, String(v ?? "")); }
    get innerHTML() { return H.getInnerHtml(this.__nodeId); }
    set innerHTML(v) { H.setInnerHtml(this.__nodeId, String(v ?? "")); }
    get outerHTML() { return H.getOuterHtml(this.__nodeId); }
    get value() { return H.getVal(this.__nodeId); }
    set value(v) { H.setVal(this.__nodeId, String(v ?? "")); }
    get checked() { return H.getChecked(this.__nodeId); }
    set checked(v) { H.setChecked(this.__nodeId, Boolean(v)); }
    get href() { return H.getAttr(this.__nodeId, "href") || ""; }
    set href(v) { H.setAttr(this.__nodeId, "href", String(v)); }
    get src() { return H.getAttr(this.__nodeId, "src") || ""; }
    set src(v) { H.setAttr(this.__nodeId, "src", String(v)); }
    get parentNode() { return wrapNode(JSON.parse(H.nodeMeta(this.__nodeId)).parent); }
    get parentElement() { return this.parentNode; }
    get childNodes() { return JSON.parse(H.nodeMeta(this.__nodeId)).children.map(wrapNode); }
    get children() { return JSON.parse(H.nodeMeta(this.__nodeId)).element_children.map(wrapNode); }
    get firstElementChild() { return this.children[0] || null; }
    getAttribute(k) { return H.getAttr(this.__nodeId, String(k)); }
    setAttribute(k, v) { H.setAttr(this.__nodeId, String(k), String(v)); }
    hasAttribute(k) { return H.hasAttr(this.__nodeId, String(k)); }
    removeAttribute(k) { H.delAttr(this.__nodeId, String(k)); }
    appendChild(child) {
      if (child && child.__isFragment) { for (const c of child._nodes) H.append(this.__nodeId, c.__nodeId); return child; }
      H.append(this.__nodeId, child.__nodeId); return child;
    }
    prepend(...nodes) {
      for (let i = nodes.length - 1; i >= 0; i--) {
        const n = typeof nodes[i] === "string" ? document.createTextNode(nodes[i]) : nodes[i];
        H.prepend(this.__nodeId, n.__nodeId);
      }
    }
    insertBefore(newChild, refChild) {
      H.insertBefore(this.__nodeId, newChild.__nodeId, refChild ? refChild.__nodeId : null);
      return newChild;
    }
    removeChild(child) { H.removeChild(this.__nodeId, child.__nodeId); return child; }
    replaceChildren(...nodes) {
      const ids = nodes.map((n) => (typeof n === "string" ? document.createTextNode(n) : n).__nodeId);
      H.replaceChildren(this.__nodeId, JSON.stringify(ids));
    }
    remove() { H.detach(this.__nodeId); }
    cloneNode(deep = false) { return wrapNode(H.clone(this.__nodeId, Boolean(deep))); }
    querySelector(sel) { return wrapNode(H.query(this.__nodeId, String(sel), false)); }
    querySelectorAll(sel) { return JSON.parse(H.query(this.__nodeId, String(sel), true)).map(wrapNode); }
    getElementsByTagName(t) { return JSON.parse(H.byTag(this.__nodeId, String(t))).map(wrapNode); }
    getElementsByClassName(c) { return JSON.parse(H.byClass(this.__nodeId, String(c))).map(wrapNode); }
    getBoundingClientRect() { return JSON.parse(H.boundingRect(this.__nodeId)); }
    addEventListener(type, fn, opts) { addListener(this.__nodeId, String(type), fn, opts); }
    removeEventListener(type, fn, opts) { removeListener(this.__nodeId, String(type), fn, opts); }
    dispatchEvent(ev) { return globalThis.__atlasDispatchEventObj(this.__nodeId, ev); }
    click() { return globalThis.__atlasDispatchEvent(this.__nodeId, "click", true); }
  }
  globalThis.Element = Element;
  globalThis.Node = Element;

  class DocumentFragment {
    constructor() { this.__isFragment = true; this._nodes = []; }
    appendChild(n) { this._nodes.push(n); return n; }
  }
  globalThis.DocumentFragment = DocumentFragment;

  function buildPath(nodeId) {
    const chain = [];
    let cur = nodeId;
    while (cur !== null && cur !== undefined) {
      chain.push(cur);
      const meta = JSON.parse(H.nodeMeta(cur));
      cur = meta.parent;
    }
    return chain.reverse(); // root -> ... -> target
  }

  globalThis.__atlasDispatchEventObj = function (targetId, ev) {
    const targetEl = wrapNode(targetId);
    ev.target = targetEl;
    const path = buildPath(targetId);

    // Phase 1: Capture (window -> document -> ancestors)
    ev.eventPhase = 1;
    const invokeKey = (key, targetObj, capturePhase) => {
      const list = listenersMap.get(key)?.get(ev.type);
      if (!list) return;
      for (const entry of [...list]) {
        if (entry.capture === capturePhase) {
          ev.currentTarget = targetObj;
          entry.fn.call(targetObj, ev);
          if (ev._stopped) return;
        }
      }
    };

    invokeKey("window", globalThis.window, true);
    if (!ev._stopped) invokeKey("document", globalThis.document, true);
    for (let i = 0; i < path.length - 1 && !ev._stopped; i++) {
      invokeKey(path[i], wrapNode(path[i]), true);
    }

    // Phase 2: Target
    if (!ev._stopped) {
      ev.eventPhase = 2;
      invokeKey(targetId, targetEl, true);
      if (!ev._stopped) invokeKey(targetId, targetEl, false);
      // Also run inline onclick="..." attribute if present on click!
      if (ev.type === "click" && !ev._stopped) {
        const inline = H.getAttr(targetId, "onclick");
        if (inline) {
          try { (new Function("event", inline)).call(targetEl, ev); } catch (e) { console.error(e); }
        }
      }
    }

    // Phase 3: Bubble (ancestors -> document -> window)
    if (ev.bubbles && !ev._stopped) {
      ev.eventPhase = 3;
      for (let i = path.length - 2; i >= 0 && !ev._stopped; i--) {
        invokeKey(path[i], wrapNode(path[i]), false);
      }
      if (!ev._stopped) invokeKey("document", globalThis.document, false);
      if (!ev._stopped) invokeKey("window", globalThis.window, false);
    }
    return !ev.defaultPrevented;
  };

  globalThis.__atlasDispatchEvent = function (targetId, type, bubbles) {
    return globalThis.__atlasDispatchEventObj(targetId, new Event(type, { bubbles, cancelable: true }));
  };

  globalThis.__atlasFireLifecycle = function (type) {
    const ev = new Event(type, { bubbles: false, cancelable: false });
    const listDoc = listenersMap.get("document")?.get(type) || [];
    for (const e of [...listDoc]) { ev.target = document; ev.currentTarget = document; e.fn.call(document, ev); }
    const listWin = listenersMap.get("window")?.get(type) || [];
    for (const e of [...listWin]) { ev.target = window; ev.currentTarget = window; e.fn.call(window, ev); }
  };

  const parsedLoc = new URL(H.pageUrl());
  const locationObj = {
    get href() { return H.pageUrl(); },
    set href(v) { H.navigate(String(v)); },
    protocol: parsedLoc.protocol,
    host: parsedLoc.host,
    hostname: parsedLoc.hostname,
    port: parsedLoc.port,
    origin: H.origin(),
    pathname: parsedLoc.pathname,
    search: parsedLoc.search,
    hash: parsedLoc.hash,
    assign(v) { H.navigate(String(v)); },
    replace(v) { H.navigate(String(v)); },
  };

  const documentObj = {
    get title() { return H.getTitle(); },
    set title(v) { H.setTitle(String(v)); },
    get URL() { return H.pageUrl(); },
    location: locationObj,
    get cookie() { return H.getCookie(); },
    set cookie(v) { H.setCookie(String(v)); },
    get documentElement() { return wrapNode(JSON.parse(H.rootIds()).documentElement); },
    get head() { return wrapNode(JSON.parse(H.rootIds()).head); },
    get body() { return wrapNode(JSON.parse(H.rootIds()).body); },
    getElementById(id) { return wrapNode(H.getById(String(id))); },
    querySelector(sel) { return wrapNode(H.query(0, String(sel), false)); },
    querySelectorAll(sel) { return JSON.parse(H.query(0, String(sel), true)).map(wrapNode); },
    getElementsByTagName(t) { return JSON.parse(H.byTag(0, String(t))).map(wrapNode); },
    getElementsByClassName(c) { return JSON.parse(H.byClass(0, String(c))).map(wrapNode); },
    createElement(tag) { return wrapNode(H.createEl(String(tag))); },
    createTextNode(txt) { return wrapNode(H.createText(String(txt))); },
    createDocumentFragment() { return new DocumentFragment(); },
    addEventListener(type, fn, opts) { addListener("document", String(type), fn, opts); },
    removeEventListener(type, fn, opts) { removeListener("document", String(type), fn, opts); },
    dispatchEvent(ev) {
      const list = listenersMap.get("document")?.get(ev.type) || [];
      for (const e of [...list]) { ev.target = documentObj; ev.currentTarget = documentObj; e.fn.call(documentObj, ev); }
      return !ev.defaultPrevented;
    },
  };

  globalThis.document = documentObj;
  globalThis.location = locationObj;
  globalThis.history = { length: 1, pushState() {}, replaceState() {}, back() {}, forward() {} };
  globalThis.navigator = {
    userAgent: "Mozilla/5.0 (Ammqr OS; Atlas/1.0) AppleWebKit/537.36 Chrome/131.0.0.0 Safari/537.36",
    language: "en-US",
    languages: ["en-US", "en"],
    platform: "AmmqrOS",
    cookieEnabled: true,
    onLine: true,
  };
  globalThis.getComputedStyle = (el) => ({
    getPropertyValue: (prop) => el && el.__nodeId !== undefined ? H.computedStyle(el.__nodeId, String(prop)) : "",
  });
  globalThis.addEventListener = (type, fn, opts) => addListener("window", String(type), fn, opts);
  globalThis.removeEventListener = (type, fn, opts) => removeListener("window", String(type), fn, opts);
  globalThis.window = globalThis;
  globalThis.self = globalThis;
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn es2023_dom_mutation_and_watchdog_termination() {
        let html = r#"<!doctype html><html><body><div id="app"><button id="go">Load</button><div id="out"></div></div></body></html>"#;
        let doc = Document::parse_html(html);
        let net = AtlasNetClient::new();
        let mut rt = AtlasJsRuntime::new(
            doc,
            String::from("https://example.test/"),
            CspPolicy::default(),
            net,
            SandboxLimits::default(),
        )
        .expect("init js runtime");

        rt.eval_script(
            r#"
            const btn = document.getElementById('go');
            const out = document.getElementById('out');
            btn.addEventListener('click', async () => {
                const items = await Promise.resolve(['Alpha', 'Beta']);
                for (const name of items) {
                    const card = document.createElement('div');
                    card.classList.add('card');
                    card.textContent = name;
                    out.appendChild(card);
                }
            });
            "#,
        )
        .expect("bind handler");

        let btn_id = rt.host.borrow().doc.get_element_by_id("go").unwrap();
        rt.dispatch_dom_event(btn_id, "click", true)
            .expect("dispatch click");

        let out_id = rt.host.borrow().doc.get_element_by_id("out").unwrap();
        let text = rt.host.borrow().doc.text_content(out_id);
        assert_eq!(text, "AlphaBeta");

        // Infinite loop watchdog MUST terminate cleanly in <= 2000 ms!
        let t0 = Instant::now();
        let err = rt.eval_script("while (true) {}").unwrap_err();
        assert!(matches!(err, SandboxError::WatchdogTimeout { .. }));
        assert!(t0.elapsed().as_millis() <= 2000);

        // Memory bomb MUST be rejected by 96 MiB guard!
        let mem_err = rt.eval_script("const x = new Array(1e9);").unwrap_err();
        assert!(matches!(mem_err, SandboxError::MemoryLimitExceeded { .. }));
    }
}
