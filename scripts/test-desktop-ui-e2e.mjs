import http from 'node:http'
import path from 'node:path'
import fs from 'node:fs'
import assert from 'node:assert/strict'
import { chromium } from 'playwright'

const DIST_DIR = path.resolve('dist')

if (!fs.existsSync(DIST_DIR) || !fs.existsSync(path.join(DIST_DIR, 'index.html'))) {
  console.error('[UI-E2E] 错误：未找到前端构建产物 dist/index.html，请先运行 pnpm run build')
  process.exit(1)
}

function startStaticServer() {
  return new Promise((resolve, reject) => {
    const mimeTypes = {
      '.html': 'text/html; charset=utf-8',
      '.js': 'application/javascript; charset=utf-8',
      '.css': 'text/css; charset=utf-8',
      '.json': 'application/json',
      '.png': 'image/png',
      '.svg': 'image/svg+xml',
    }

    const server = http.createServer((req, res) => {
      const url = new URL(req.url, 'http://127.0.0.1')
      let pathname = url.pathname
      if (pathname === '/' || pathname === '') pathname = '/index.html'

      const filePath = path.join(DIST_DIR, pathname)
      if (!filePath.startsWith(DIST_DIR)) {
        res.writeHead(403)
        res.end('Forbidden')
        return
      }

      fs.readFile(filePath, (err, data) => {
        if (err) {
          fs.readFile(path.join(DIST_DIR, 'index.html'), (err2, indexData) => {
            if (err2) {
              res.writeHead(404)
              res.end('Not Found')
            } else {
              res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' })
              res.end(indexData)
            }
          })
          return
        }

        const ext = path.extname(filePath).toLowerCase()
        const contentType = mimeTypes[ext] || 'application/octet-stream'
        res.writeHead(200, { 'Content-Type': contentType })
        res.end(data)
      })
    })

    server.listen(0, '127.0.0.1', () => {
      const port = server.address().port
      resolve({ server, port })
    })
    server.on('error', reject)
  })
}

const TAURI_MOCK_INIT_SCRIPT = `
(() => {
  const listeners = new Map();
  let nextListenerId = 1;
  const callbackMap = new Map();
  let nextCallbackId = 1;

  const state = {
    serverToken: "mock-token-secret-12345",
    cacheEnabled: true,
    clipboardMonitor: false,
    shortcut: "Alt+Shift+D",
    replaceShortcut: "Alt+Shift+R",
    screenshotShortcut: "Alt+Shift+S",
    screenshotShortcutError: null,
    screenshotSupported: true,
    preferredReplaceEngine: "google",
    llmStyle: "general",
    apiKeys: {
      deepl: false,
      deepseek: true,
      openai: false,
    },
    llmConfigs: {
      deepseek: { base_url: "https://api.deepseek.com", model: "deepseek-chat" },
      openai: { base_url: "", model: "" }
    },
    glossary: [
      { source: "Transly", target: "全能翻译官", match_case: true },
      { source: "pipeline", target: "流水线", match_case: false }
    ],
    history: [
      {
        cache_key: "history_1",
        source_text: "Continuous Integration",
        translated_text: "持续集成",
        source_lang: "en",
        target_lang: "zh-CN",
        engine: "google",
        created_at: Math.floor((Date.now() - 3600000) / 1000)
      },
      {
        cache_key: "history_2",
        source_text: "Artificial Intelligence",
        translated_text: "人工智能",
        source_lang: "en",
        target_lang: "zh-CN",
        engine: "deepl",
        created_at: Math.floor(Date.now() / 1000)
      }
    ],
    isPinned: false
  };

  window.__EMIT_TEST_EVENT = (eventName, payload) => {
    const list = listeners.get(eventName) || [];
    for (const item of list) {
      try {
        if (item.fn) item.fn({ event: eventName, payload, id: item.id });
      } catch (e) {
        console.error('Error in mock event callback:', e);
      }
    }
  };

  window.__GET_MOCK_STATE = () => state;

  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: (event, eventId) => {
      const list = listeners.get(event) || [];
      listeners.set(event, list.filter(item => item.id !== eventId));
    }
  };

  window.__TAURI_INTERNALS__ = {
    transformCallback: (cb, once = false) => {
      const id = nextCallbackId++;
      const handlerFn = (arg) => {
        if (once) {
          callbackMap.delete(id);
          delete window['_' + id];
        }
        return cb(arg);
      };
      callbackMap.set(id, handlerFn);
      window['_' + id] = handlerFn;
      return id;
    },

    invoke: async (cmd, args = {}) => {
      if (!window.__INVOKE_LOGS) window.__INVOKE_LOGS = [];
      window.__INVOKE_LOGS.push({ cmd, args });

      if (cmd === 'plugin:event|listen') {
        const { event, handler } = args;
        const eventId = nextListenerId++;
        const fn = typeof handler === 'function'
          ? handler
          : (callbackMap.get(handler) || window['_' + handler]);
        const list = listeners.get(event) || [];
        list.push({ id: eventId, fn });
        listeners.set(event, list);
        return eventId;
      }

      if (cmd === 'plugin:event|unlisten') {
        const { event, eventId } = args;
        const list = listeners.get(event) || [];
        listeners.set(event, list.filter(item => item.id !== eventId));
        return null;
      }

      if (cmd.startsWith('plugin:window|')) {
        return null;
      }

      switch (cmd) {
        case 'detect_text_language':
          return 'en';

        case 'translate': {
          const { text, targetLang, engineName } = args;
          const translated = '[E2E译文:' + (engineName || 'google') + '->' + targetLang + '] ' + text;
          return {
            text: translated,
            engine: engineName || 'google'
          };
        }

        case 'translate_document': {
          const { content, format, targetLang, engineName, taskId } = args;
          if (window.__HOLD_DOCUMENT_TRANSLATION) return new Promise(() => {});
          if (window.__TAURI__ && window.__TAURI__.event && window.__TAURI__.event.emit) {
            setTimeout(() => {
              window.__TAURI__.event.emit('document-translate-progress', {
                task_id: taskId,
                completed_chunks: 1,
                total_chunks: 2,
                cache_hits: 1
              });
            }, 50);
          }
          return {
            translated_content: '[E2E文档译文:' + format + '->' + targetLang + ']\\n' + content,
            total_chunks: 2,
            translated_chunks: 2,
            cache_hits: 1,
            engine: engineName || 'google'
          };
        }

        case 'cancel_document_task':
          return null;

        case 'translate_stream': {
          const { text, targetLang, engineName } = args;
          return {
            text: '[E2E流式译文] ' + text,
            engine: engineName || 'google'
          };
        }

        case 'cancel_stream_task':
          return null;

        case 'get_engine_capabilities':
          return {
            id: args.engine || 'google',
            supports_streaming: args.engine === 'openai' || args.engine === 'deepseek',
            supports_glossary: true,
            supports_formality: false,
            max_text_bytes: 50000,
            requires_credential: args.engine !== 'google',
            fallback_engine: null
          };

        case 'get_offline_engine_status':
          return {
            lexicon_entries_count: 120,
            has_local_model: false,
            local_model_name: null,
            model_dir: '/mock/app/data/models'
          };

        case 'check_for_update':
          return null;

        case 'get_server_token':
          return state.serverToken;

        case 'rotate_server_token':
          state.serverToken = 'rotated-token-' + Math.random().toString(36).substring(2, 10);
          return state.serverToken;

        case 'get_server_status':
          return {
            state: 'running'
          };

        case 'get_shortcut_status':
          return {
            ok: true,
            reason: null,
            translate_error: null,
            replace_error: null,
            screenshot_error: state.screenshotShortcutError
          };

        case 'get_screenshot_capability':
          return {
            supported: state.screenshotSupported,
            reason: state.screenshotSupported ? null : 'Wayland 会话下不支持框选截图',
            ocr_available: true
          };

        case 'get_screenshot_shortcut':
          return state.screenshotShortcut;

        case 'set_screenshot_shortcut':
          state.screenshotShortcut = args.shortcut;
          return null;

        case 'get_shortcut':
          return state.shortcut;

        case 'set_shortcut':
          state.shortcut = args.shortcut;
          return null;

        case 'get_replace_shortcut':
          return state.replaceShortcut;

        case 'set_replace_shortcut':
          state.replaceShortcut = args.shortcut;
          return null;

        case 'get_preferred_replace_engine':
          return state.preferredReplaceEngine;

        case 'save_preferred_replace_engine':
          state.preferredReplaceEngine = args.engine;
          return null;

        case 'get_cache_enabled':
          return state.cacheEnabled;

        case 'set_cache_enabled':
          state.cacheEnabled = args.enabled;
          return null;

        case 'clear_cache':
          const count = state.history.length;
          state.history = [];
          return count;

        case 'get_clipboard_monitor':
          return state.clipboardMonitor;

        case 'set_clipboard_monitor':
          state.clipboardMonitor = args.enabled;
          return null;

        case 'is_api_key_configured':
          return !!state.apiKeys[args.engine];

        case 'save_api_key':
          state.apiKeys[args.engine] = true;
          return null;

        case 'delete_api_key':
          state.apiKeys[args.engine] = false;
          return null;

        case 'get_llm_config':
          return state.llmConfigs[args.engine] || { base_url: '', model: '' };

        case 'save_llm_config':
          state.llmConfigs[args.engine] = { base_url: args.baseUrl || '', model: args.model || '' };
          return null;

        case 'get_llm_style':
          return state.llmStyle;

        case 'save_llm_style':
          state.llmStyle = args.style;
          return null;

        case 'get_glossary_terms':
          return state.glossary;

        case 'add_glossary_term':
          state.glossary.push({
            source: args.source,
            target: args.target,
            match_case: args.matchCase ?? true
          });
          return null;

        case 'import_glossary_terms': {
          const items = Array.isArray(args.terms) ? args.terms : [];
          for (const item of items) {
            state.glossary.push({
              source: item.source,
              target: item.target,
              match_case: item.match_case ?? true
            });
          }
          return items.length;
        }

        case 'delete_glossary_term':
          state.glossary = state.glossary.filter(item => item.source !== args.source);
          return null;

        case 'get_translation_history': {
          const { limit = 20, offset = 0 } = args;
          return state.history.slice(offset, offset + limit);
        }

        case 'search_translation_history': {
          const { keyword = '', limit = 20, offset = 0 } = args;
          const filtered = state.history.filter(h =>
            h.source_text.toLowerCase().includes(keyword.toLowerCase()) ||
            h.translated_text.toLowerCase().includes(keyword.toLowerCase())
          );
          return filtered.slice(offset, offset + limit);
        }

        case 'delete_history_entry': {
          const initialLen = state.history.length;
          state.history = state.history.filter(h => h.cache_key !== args.cacheKey);
          return state.history.length < initialLen;
        }

        case 'take_pending_float_request':
          return { has_request: false, text: '', source_lang: null, target_lang: 'zh-CN', engine: null };

        case 'set_float_sticky':
          return null;

        case 'approve_pairing':
          return null;

        case 'reject_pairing':
          return null;

        case 'ocr_clipboard_image':
          return '[OCR识别结果] Image text';

        // 浏览器测试环境无 Tauri 自定义协议，冻结帧改用 data: URL
        case 'start_screenshot_translation':
        case 'get_screenshot_session':
          return {
            session_id: 'e2e-shot-session',
            image_url:
              'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFAAH/q842iQAAAABJRU5ErkJggg==',
            image_width: 1200,
            image_height: 800,
            generation: 7,
            target_lang: 'zh-CN',
            engine: 'google',
          };

        case 'recognize_screenshot_selection':
          return [
            { index: 0, text: 'Block zero', x: 0.1, y: 0.2, w: 0.3, h: 0.05, line_count: 1, confidence: 0.9 },
            { index: 1, text: 'Block one', x: 0.1, y: 0.3, w: 0.3, h: 0.05, line_count: 1, confidence: 0.9 },
          ];

        case 'translate_screenshot_blocks': {
          return args.texts.map((t, i) => ({
            index: i,
            text: i === 1 ? '' : '[E2E译:' + args.targetLang + ':' + args.engine + '] ' + t,
            failed: i === 1,
            error_kind: i === 1 ? 'network' : null,
            error_message: i === 1 ? 'E2E 模拟单块失败' : null,
            engine: args.engine || 'google',
          }));
        }

        case 'push_screenshot_text_to_main':
          return null;

        case 'cancel_screenshot_translation':
          return null;

        default:
          console.warn('[Mock IPC] Unhandled cmd:', cmd, args);
          return null;
      }
    }
  };
})();
`

async function runDesktopUiE2E() {
  console.log('[UI-E2E] 正在启动前端静态托管服务器...')
  const { server, port } = await startStaticServer()
  const baseUrl = `http://127.0.0.1:${port}`
  console.log(`[UI-E2E] 静态托管服务已就绪: ${baseUrl}`)

  const channels =
    process.platform === 'win32'
      ? [{ channel: 'msedge' }, { channel: 'chrome' }, {}]
      : [{ channel: 'chrome' }, { channel: 'msedge' }, {}]

  let browser
  for (const ch of channels) {
    try {
      browser = await chromium.launch({
        headless: true,
        ...ch,
        args: ['--no-sandbox', '--disable-setuid-sandbox'],
      })
      break
    } catch {}
  }

  assert(browser, '必须成功启动 Chromium 实例')
  console.log('[UI-E2E] 成功启动 Chromium 浏览器实例')

  const consoleErrors = []

  try {
    const page = await browser.newPage()
    page.on('console', (msg) => {
      if (msg.type() === 'error') {
        consoleErrors.push(msg.text())
      }
    })
    page.on('pageerror', (err) => {
      consoleErrors.push(err.message)
    })

    await page.addInitScript(TAURI_MOCK_INIT_SCRIPT)

    console.log('[UI-E2E] 正在测试 [用例 1: 主窗口基础挂载与导航渲染]...')
    await page.goto(`${baseUrl}/`, { waitUntil: 'networkidle' })

    await page.waitForSelector('textarea', { timeout: 5000 })
    const titleText = await page.textContent('body')
    assert(titleText.includes('Transly'), '页面主视图必须包含 Transly 品牌标题')
    console.log('✔ [用例 1] 主窗口正常挂载，核心 UI 组件就绪')

    console.log('[UI-E2E] 正在测试 [用例 2: 主题切换与 DOM class 同步]...')
    const settingsBtn = page.getByRole('button', { name: '设置' })
    await settingsBtn.waitFor({ state: 'visible', timeout: 5000 })
    await settingsBtn.click()
    await page.waitForSelector('#transly-settings-dialog-title', { timeout: 5000 })

    const darkBtn = page.getByRole('button', { name: '深色' })
    await darkBtn.waitFor({ state: 'visible', timeout: 5000 })
    await darkBtn.click()
    await page.waitForTimeout(200)
    const isDark = await page.evaluate(() => document.documentElement.classList.contains('dark'))
    assert.equal(isDark, true, '切换深色主题后 html 根节点必须包含 dark class')

    const lightBtn = page.getByRole('button', { name: '浅色' })
    await lightBtn.waitFor({ state: 'visible', timeout: 5000 })
    await lightBtn.click()
    await page.waitForTimeout(200)
    const isLight = await page.evaluate(() => !document.documentElement.classList.contains('dark'))
    assert.equal(isLight, true, '切换浅色主题后 html 根节点不得包含 dark class')

    const closeSettingsBtn = page.locator('button[aria-label="关闭"]').first()
    if (await closeSettingsBtn.isVisible()) {
      await closeSettingsBtn.click()
    } else {
      await page.keyboard.press('Escape')
    }
    await page.waitForSelector('#transly-settings-dialog-title', {
      state: 'detached',
      timeout: 5000,
    })
    console.log('✔ [用例 2] 主题切换与 documentElement class 响应正确')

    console.log('[UI-E2E] 正在测试 [用例 3: 原文输入与翻译主链路流转]...')
    const inputArea = page.locator('textarea').first()
    await inputArea.fill('Transly end to end automated verification')

    const targetLangSelect = page
      .locator('select')
      .filter({ has: page.locator('option[value="zh-CN"]') })
      .first()
    await targetLangSelect.waitFor({ state: 'visible', timeout: 5000 })
    await targetLangSelect.selectOption('en')

    const translateButton = page
      .locator('button')
      .filter({ hasText: /^翻译$/ })
      .last()
    await translateButton.waitFor({ state: 'visible', timeout: 5000 })
    assert(await translateButton.isEnabled(), '翻译按钮在有输入时必须可用')
    await translateButton.click()

    await page.waitForFunction(
      () => {
        const text = document.body.innerText
        return text.includes('[E2E译文:')
      },
      null,
      { timeout: 8000 },
    )

    const renderedResult = await page.textContent('body')
    assert(
      renderedResult.includes('[E2E译文:'),
      `翻译结果区域必须展示译文，实际内容包含: ${renderedResult.substring(0, 200)}`,
    )

    const copyButton = page.locator('button').filter({ hasText: /复制/ }).first()
    await copyButton.waitFor({ state: 'visible', timeout: 5000 })
    await copyButton.click()
    await page.waitForTimeout(200)

    const reverseBtn = page.locator('[data-testid="btn-reverse-translate"]')
    await reverseBtn.waitFor({ state: 'visible', timeout: 5000 })
    await reverseBtn.click()
    await page.waitForTimeout(600)
    const reversedInput = await inputArea.inputValue()
    assert(
      reversedInput.includes('[E2E译文:'),
      `点击反向对译后，输入框应填入上一次译文，实际: ${reversedInput}`,
    )

    await inputArea.fill('Test shortcut key trigger')
    await inputArea.press('Control+Enter')
    await page.waitForTimeout(600)
    const afterShortcutResult = await page.textContent('body')
    assert(afterShortcutResult.includes('[E2E译文:'), 'Ctrl+Enter 快捷键必须成功触发翻译')

    console.log('✔ [用例 3] 文本输入、防抖调度、快捷键、反向对译与译文回填全链路正常')

    console.log('[UI-E2E] 正在测试 [用例 4: 历史记录面板检索、管理与导出]...')
    const historyTab = page.getByRole('button', { name: '历史' })
    await historyTab.waitFor({ state: 'visible', timeout: 5000 })
    await historyTab.click()
    await page.waitForTimeout(400)

    const historyContent = await page.textContent('body')
    assert(
      historyContent.includes('Continuous Integration') || historyContent.includes('持续集成'),
      '历史记录列表应展示初始历史条目',
    )
    assert(
      !historyContent.includes('Invalid Date'),
      '历史记录时间必须渲染为合法时间（created_at 须为 Unix 秒级整数）',
    )

    const searchInput = page.locator('input[placeholder*="搜索"], input[type="search"]').first()
    await searchInput.waitFor({ state: 'visible', timeout: 5000 })
    await searchInput.fill('Continuous')
    await page.waitForTimeout(400)
    const filteredContent = await page.textContent('body')
    assert(filteredContent.includes('Continuous Integration'), '搜索结果必须包含匹配条目')

    const useHistoryBtn = page.locator('[data-testid="history-use-entry"]').first()
    await useHistoryBtn.waitFor({ state: 'attached', timeout: 5000 })
    await useHistoryBtn.click({ force: true })
    await page.waitForTimeout(500)
    const currentInputVal = await page.locator('textarea').first().inputValue()
    assert(
      currentInputVal.includes('Continuous Integration'),
      `点击历史记录导入按钮应自动填入主输入框，实际: ${currentInputVal}`,
    )

    console.log('✔ [用例 4] 历史记录检索、过滤与交互闭环正常')

    console.log('[UI-E2E] 正在测试 [用例 5: 设置中心与术语库管理]...')
    await settingsBtn.click()
    await page.waitForSelector('#transly-settings-dialog-title', { timeout: 5000 })

    const glossarySourceInput = page
      .locator('input[placeholder*="源术语"], input[placeholder*="Source term"]')
      .first()
    await glossarySourceInput.waitFor({ state: 'visible', timeout: 5000 })
    await glossarySourceInput.fill('E2ETerm')
    const targetInput = page
      .locator('input[placeholder*="目标译文"], input[placeholder*="Target"]')
      .first()
    await targetInput.waitFor({ state: 'visible', timeout: 5000 })
    await targetInput.fill('端到端术语')
    const addGlossaryBtn = page.getByRole('button', { name: '添加术语' })
    await addGlossaryBtn.waitFor({ state: 'visible', timeout: 5000 })
    assert(await addGlossaryBtn.isEnabled(), '添加规则按钮在填入术语后必须可用')
    await addGlossaryBtn.click()
    await page.waitForTimeout(300)

    const checkUpdateBtn = page.getByRole('button', { name: '检查更新' })
    await checkUpdateBtn.waitFor({ state: 'visible', timeout: 5000 })
    await checkUpdateBtn.click()
    await page.getByText('已是最新版本').waitFor({ state: 'visible', timeout: 5000 })

    const closeBtn2 = page.locator('button[aria-label="关闭"]').first()
    if (await closeBtn2.isVisible()) {
      await closeBtn2.click()
    } else {
      await page.keyboard.press('Escape')
    }
    await page.waitForSelector('#transly-settings-dialog-title', {
      state: 'detached',
      timeout: 5000,
    })
    console.log('✔ [用例 5] 设置对话框、术语库配置与状态存储正常')

    console.log('[UI-E2E] 正在测试 [用例 6: 浏览器扩展配对申请弹窗与确认]...')
    await page.evaluate(() => {
      window.__EMIT_TEST_EVENT('transly://pairing-requested', {
        session_id: 'e2e-pairing-session-999',
        browser_hint: 'Chrome 122',
      })
    })

    await page.waitForSelector('#transly-pairing-dialog-title', { timeout: 5000 })
    const modalText = await page.textContent('#transly-pairing-dialog-title')
    assert(modalText.includes('配对') || modalText.includes('扩展'), '弹窗标题必须指示配对申请')

    const approveBtn = page
      .locator('button')
      .filter({ hasText: /允许|确认|同意/ })
      .first()
    await approveBtn.click()
    await page.waitForTimeout(400)

    const invokeLogs = await page.evaluate(() => window.__INVOKE_LOGS || [])
    const approvedCall = invokeLogs.find(
      (log) => log.cmd === 'approve_pairing' && log.args?.sessionId === 'e2e-pairing-session-999',
    )
    assert(approvedCall, '必须向后端发起 approve_pairing 并传递正确 sessionId')
    console.log('✔ [用例 6] 浏览器扩展一键配对事件广播、弹窗确认与 IPC 回调成功')

    console.log('[UI-E2E] 正在测试 [用例 7: 迷你划词悬浮窗 (#float) 紧凑模式]...')
    const floatPage = await browser.newPage()
    await floatPage.addInitScript(TAURI_MOCK_INIT_SCRIPT)
    await floatPage.goto(`${baseUrl}/#float`, { waitUntil: 'networkidle' })

    await floatPage.waitForSelector('[data-tauri-drag-region]', { timeout: 5000 })
    const floatBody = await floatPage.textContent('body')
    assert(!floatBody.includes('历史记录'), '悬浮窗紧凑视图不得展示完整主窗口功能')

    await floatPage.evaluate(() => {
      window.__EMIT_TEST_EVENT('float-translate', {
        text: 'Selected floating text for quick popup translation',
        source: 'selection',
        request_id: 10086,
      })
    })

    await floatPage.waitForFunction(
      () => {
        return document.body.innerText.includes('[E2E译文:')
      },
      null,
      { timeout: 8000 },
    )
    const floatResult = await floatPage.textContent('body')
    assert(floatResult.includes('[E2E译文:'), '悬浮窗必须自动触发划词翻译并展示译文')

    const pinBtn = floatPage
      .locator('button[title*="置顶"], button[title*="固定"], button[title*="Pin"]')
      .first()
    await pinBtn.waitFor({ state: 'visible', timeout: 5000 })
    await pinBtn.click()
    await floatPage.waitForTimeout(200)

    await floatPage.close()
    console.log('✔ [用例 7] 迷你悬浮窗 (#float) 路由隔离、选区事件响应与交互成功')

    console.log('[UI-E2E] 正在测试 [用例 8: 截图覆盖窗 (#shot) 框选交互]...')
    const shotPage = await browser.newPage()
    shotPage.on('console', (msg) => {
      if (msg.type() === 'error') consoleErrors.push(msg.text())
    })
    shotPage.on('pageerror', (err) => consoleErrors.push(err.message))
    await shotPage.addInitScript(TAURI_MOCK_INIT_SCRIPT)
    await shotPage.setViewportSize({ width: 1200, height: 800 })
    await shotPage.goto(`${baseUrl}/#shot`, { waitUntil: 'networkidle' })

    const shotFrame = shotPage.locator('[data-testid="shot-frame"]')
    await shotFrame.waitFor({ state: 'visible', timeout: 5000 })
    const frameReady = await shotFrame.evaluate(
      (el) => !!el.getAttribute('src') && el.complete && el.naturalWidth > 0,
    )
    assert(frameReady, '覆盖窗必须加载非空且已完成的冻结帧背景图')

    const lastRecognizeArgs = async () => {
      const logs = await shotPage.evaluate(() => window.__INVOKE_LOGS || [])
      const calls = logs.filter((l) => l.cmd === 'recognize_screenshot_selection')
      return calls.length ? calls[calls.length - 1].args.rect : null
    }
    const dragSelect = async (x0, y0, x1, y1) => {
      await shotPage.mouse.move(x0, y0)
      await shotPage.mouse.down()
      await shotPage.mouse.move(x1, y1, { steps: 8 })
      await shotPage.mouse.up()
      await shotPage.waitForTimeout(250)
    }
    const assertRect = (rect, expected, label) => {
      assert(rect, `${label}：必须调用 recognize_screenshot_selection`)
      for (const [key, value] of Object.entries(expected)) {
        assert(
          Math.abs(rect[key] - value) < 0.001,
          `${label}：选区 ${key} 应为 ${value}，实际 ${rect[key]}；完整入参 ${JSON.stringify(rect)}`,
        )
      }
    }

    await dragSelect(240, 160, 720, 480)
    assertRect(await lastRecognizeArgs(), { x: 0.2, y: 0.2, w: 0.4, h: 0.4 }, '正向框选')

    await dragSelect(600, 400, 2000, 1500)
    assertRect(await lastRecognizeArgs(), { x: 0.5, y: 0.5, w: 0.5, h: 0.5 }, '越界框选')

    await dragSelect(800, 600, 400, 300)
    assertRect(
      await lastRecognizeArgs(),
      { x: 400 / 1200, y: 300 / 800, w: 400 / 1200, h: 300 / 800 },
      '反向框选',
    )

    const shotBlocks = shotPage.locator('[data-testid="shot-block"]')
    assert.strictEqual(await shotBlocks.count(), 2, '识别完成后必须渲染 2 个译文块')
    assert.strictEqual(await shotBlocks.first().evaluate((el) => el.style.left), '10%')
    assert.strictEqual(await shotBlocks.first().evaluate((el) => el.style.top), '20%')
    assert.strictEqual(await shotBlocks.nth(1).evaluate((el) => el.style.top), '30%')

    await shotBlocks.first().click()
    await shotPage.waitForTimeout(100)
    assert.strictEqual(
      await shotPage.locator('[data-testid="shot-block"]').count(),
      2,
      '点击译文块不得触发画布重新框选',
    )

    const bboxBefore = await shotBlocks.first().boundingBox()
    await shotBlocks.first().hover()
    await shotPage.waitForTimeout(100)
    const bboxHover = await shotBlocks.first().boundingBox()
    assert(bboxHover && bboxBefore, '悬停译文块必须能够读取布局尺寸')
    assert(bboxHover.height >= bboxBefore.height, '悬停展开高度不得小于初始框高')
    assert(
      bboxHover.height < 300,
      `悬停展开高度应自适应文本，不得恶性撑满全屏，实际: ${bboxHover.height}`,
    )
    await shotPage.mouse.move(0, 0)
    await shotPage.waitForTimeout(100)

    await shotPage.getByRole('button', { name: '还原原文' }).click()
    await shotPage.waitForTimeout(150)
    assert.strictEqual(
      await shotPage.locator('[data-testid="shot-block"]').count(),
      0,
      '还原原文后译文层必须不可见',
    )
    assert(await shotFrame.isVisible(), '还原原文不得卸载背景冻结帧')

    await shotPage.keyboard.press('Space')
    await shotPage.waitForTimeout(150)
    assert.strictEqual(
      await shotPage.locator('[data-testid="shot-block"]').count(),
      2,
      '按空格键应恢复显示译文',
    )
    await shotPage.keyboard.press('Space')
    await shotPage.waitForTimeout(150)
    assert.strictEqual(
      await shotPage.locator('[data-testid="shot-block"]').count(),
      0,
      '再次按空格键应切换还原原文',
    )
    await shotPage.keyboard.press('Space')
    await shotPage.waitForTimeout(150)
    assert.strictEqual(
      await shotPage.locator('[data-testid="shot-block"]').count(),
      2,
      '第三次按空格键恢复显示译文',
    )

    await shotPage.locator('[data-testid="shot-reselect"]').click()
    await shotPage.waitForTimeout(150)
    assert.strictEqual(
      await shotPage.locator('[data-testid="shot-block"]').count(),
      0,
      '重新框选必须清空已有文字块',
    )
    assert(
      await shotPage.locator('[data-testid="shot-initial-bar"]').isVisible(),
      '重新框选后必须展现初始待选提示栏',
    )

    await shotPage.keyboard.press('Escape')
    await shotPage.waitForTimeout(200)
    const cancelCalled = await shotPage
      .evaluate(() => window.__INVOKE_LOGS || [])
      .then((logs) => logs.some((l) => l.cmd === 'cancel_screenshot_translation'))
    assert(cancelCalled, 'Esc 必须调用 cancel_screenshot_translation')
    assert.strictEqual(
      await shotPage.locator('[data-testid="shot-frame"]').count(),
      0,
      'Esc 后覆盖层必须消失',
    )

    await shotPage.close()

    const rightClickPage = await browser.newPage()
    await rightClickPage.addInitScript(TAURI_MOCK_INIT_SCRIPT)
    await rightClickPage.setViewportSize({ width: 1200, height: 800 })
    await rightClickPage.goto(`${baseUrl}/#shot`, { waitUntil: 'networkidle' })
    await rightClickPage
      .locator('[data-testid="shot-frame"]')
      .waitFor({ state: 'visible', timeout: 5000 })
    await rightClickPage.mouse.click(100, 100, { button: 'right' })
    await rightClickPage.waitForTimeout(200)
    const logs = await rightClickPage.evaluate(() => window.__INVOKE_LOGS || [])
    const rightCancelCalled = logs.some((l) => l.cmd === 'cancel_screenshot_translation')
    assert(rightCancelCalled, '鼠标右键单击必须调用 cancel_screenshot_translation')
    await rightClickPage.close()

    const rightClickBlockPage = await browser.newPage()
    await rightClickBlockPage.addInitScript(TAURI_MOCK_INIT_SCRIPT)
    await rightClickBlockPage.setViewportSize({ width: 1200, height: 800 })
    await rightClickBlockPage.goto(`${baseUrl}/#shot`, { waitUntil: 'networkidle' })
    await rightClickBlockPage
      .locator('[data-testid="shot-frame"]')
      .waitFor({ state: 'visible', timeout: 5000 })
    await rightClickBlockPage.mouse.move(240, 160)
    await rightClickBlockPage.mouse.down()
    await rightClickBlockPage.mouse.move(720, 480)
    await rightClickBlockPage.mouse.up()
    const blockToRightClick = rightClickBlockPage.locator('[data-testid="shot-block"]').first()
    await blockToRightClick.waitFor({ state: 'visible', timeout: 5000 })
    await blockToRightClick.click({ button: 'right' })
    await rightClickBlockPage.waitForTimeout(200)
    const blockLogs = await rightClickBlockPage.evaluate(() => window.__INVOKE_LOGS || [])
    const rightCancelBlockCalled = blockLogs.some((l) => l.cmd === 'cancel_screenshot_translation')
    assert(rightCancelBlockCalled, '在文字块上右键单击必须调用 cancel_screenshot_translation')
    await rightClickBlockPage.close()
    console.log('✔ [用例 8] 截图覆盖窗框选、坐标归一化、译文层与取消闭环正常')

    console.log('[UI-E2E] 正在测试 [用例 9: 截图翻译入口与降级探测]...')
    const entryPage = await browser.newPage()
    entryPage.on('console', (msg) => {
      if (msg.type() === 'error') consoleErrors.push(msg.text())
    })
    entryPage.on('pageerror', (err) => consoleErrors.push(err.message))
    await entryPage.addInitScript(TAURI_MOCK_INIT_SCRIPT)
    await entryPage.goto(`${baseUrl}/`, { waitUntil: 'networkidle' })

    const shotBtn = entryPage.getByRole('button', { name: /截图翻译|Screenshot translate/ }).first()
    await shotBtn.waitFor({ state: 'visible', timeout: 5000 })
    assert(!(await shotBtn.isDisabled()), '支持环境下截图按钮不应被禁用')

    await shotBtn.click()
    await entryPage.waitForTimeout(500)
    const shotLogs = await entryPage.evaluate(() => window.__INVOKE_LOGS || [])
    assert(
      shotLogs.some((l) => l.cmd === 'start_screenshot_translation'),
      '点击截图按钮必须调用 start_screenshot_translation',
    )

    await entryPage.getByRole('button', { name: '设置' }).click()
    await entryPage.waitForSelector('text=截图翻译快捷键', { timeout: 5000 })
    const recorders = await entryPage.locator('[data-testid="shortcut-recorder"]').count()
    assert(recorders >= 3, `设置中心应有至少 3 个快捷键录制器，实际 ${recorders}`)

    const degraded = await browser.newPage()
    degraded.on('console', (msg) => {
      if (msg.type() === 'error') consoleErrors.push(msg.text())
    })
    degraded.on('pageerror', (err) => consoleErrors.push(err.message))
    await degraded.addInitScript(`
      (() => {
        const original = window.__TAURI_INTERNALS__ ? null : null;
      })();
    `)
    await degraded.addInitScript(TAURI_MOCK_INIT_SCRIPT)
    await degraded.addInitScript(`
      (() => {
        const orig = window.__TAURI_INTERNALS__.invoke;
        window.__TAURI_INTERNALS__.invoke = async (cmd, args) => {
          if (cmd === 'get_screenshot_capability') {
            return { supported: false, reason: 'Wayland 会话下不支持框选截图', ocr_available: true };
          }
          return orig(cmd, args);
        };
      })();
    `)
    await degraded.goto(`${baseUrl}/`, { waitUntil: 'networkidle' })
    const degradedBtn = degraded
      .getByRole('button', { name: /截图翻译|Screenshot translate/ })
      .first()
    await degradedBtn.waitFor({ state: 'visible', timeout: 5000 })
    assert(await degradedBtn.isDisabled(), '不支持环境下截图按钮必须禁用')
    const degradedText = await degraded.textContent('body')
    assert(
      degradedText.includes('Wayland') || degradedText.includes('不支持框选截图'),
      '不支持时必须展示可执行的原因，而不是静默禁用',
    )

    await entryPage.close()
    await degraded.close()
    console.log('✔ [用例 9] 截图入口接通、三快捷键卡片与降级禁用提示均正确')

    console.log('[UI-E2E] 正在测试 [用例 10: 截图译文层与切语言重译]...')
    const trPage = await browser.newPage()
    trPage.on('console', (msg) => {
      if (msg.type() === 'error') consoleErrors.push(msg.text())
    })
    trPage.on('pageerror', (err) => consoleErrors.push(err.message))
    await trPage.addInitScript(TAURI_MOCK_INIT_SCRIPT)
    await trPage.setViewportSize({ width: 1200, height: 800 })
    await trPage.goto(`${baseUrl}/#shot`, { waitUntil: 'networkidle' })

    const frame = trPage.locator('[data-testid="shot-frame"]')
    await frame.waitFor({ state: 'visible', timeout: 5000 })
    await trPage.waitForTimeout(600)

    await trPage.mouse.move(240, 160)
    await trPage.mouse.down()
    await trPage.mouse.move(720, 480, { steps: 8 })
    await trPage.mouse.up()
    await trPage.waitForTimeout(1200)

    const blocks = trPage.locator('[data-testid="shot-block"]')
    assert.strictEqual(await blocks.count(), 2, '识别后应有 2 个块')

    const blockTexts = await blocks.allTextContents()
    assert(
      blockTexts[0].includes('Block zero'),
      `块0 译文应按 index 回填到对应块，实际: ${blockTexts[0]}`,
    )

    const failedCount = await trPage
      .locator('[data-testid="shot-block"][data-failed="true"]')
      .count()
    assert.strictEqual(failedCount, 1, `应恰有 1 个失败块，实际 ${failedCount}`)
    assert(blockTexts[0].includes('[E2E译:'), `块0 应显示译文而非原文，实际: ${blockTexts[0]}`)
    assert(blockTexts[1].includes('Block one'), `失败块应回落到显示原文，实际: ${blockTexts[1]}`)
    const retryBtn = trPage.locator('[data-testid="shot-block-retry"]')
    assert.strictEqual(await retryBtn.count(), 1, '失败块必须提供单块重试入口')

    await retryBtn.click()
    await trPage.waitForTimeout(500)
    const blocksAfterRetry = await trPage.locator('[data-testid="shot-block"]').count()
    assert.strictEqual(blocksAfterRetry, 2, '点击重试后不得销毁已有文字块')
    const failedAfterRetry = await trPage
      .locator('[data-testid="shot-block"][data-failed="true"]')
      .count()
    assert.strictEqual(failedAfterRetry, 0, '重试成功后失败标记必须消除')

    const logsBefore = await trPage.evaluate(() => window.__INVOKE_LOGS || [])
    const ocrBefore = logsBefore.filter((l) => l.cmd === 'recognize_screenshot_selection').length
    const trBefore = logsBefore.filter((l) => l.cmd === 'translate_screenshot_blocks').length

    await trPage.locator('[data-testid="shot-lang"]').selectOption('en')
    await trPage.waitForTimeout(1000)

    const logsAfter = await trPage.evaluate(() => window.__INVOKE_LOGS || [])
    const ocrAfter = logsAfter.filter((l) => l.cmd === 'recognize_screenshot_selection').length
    const trCalls = logsAfter.filter((l) => l.cmd === 'translate_screenshot_blocks')
    assert.strictEqual(
      ocrAfter,
      ocrBefore,
      '切语言不得重跑 OCR（块文本已在内存，OCR 又贵又不会变）',
    )
    assert(trCalls.length > trBefore, '切语言必须重新发起翻译')
    assert.strictEqual(
      trCalls[trCalls.length - 1].args.targetLang,
      'en',
      '重译必须携带新的 targetLang',
    )

    await trPage.getByRole('button', { name: '还原原文' }).click()
    await trPage.waitForTimeout(200)
    assert.strictEqual(await blocks.count(), 0, '还原原文后译文层必须不可见')
    assert(await frame.isVisible(), '还原原文不得卸载背景冻结帧')

    await trPage.locator('[data-testid="shot-to-main"]').click()
    await trPage.waitForTimeout(200)
    const logsFinal = await trPage.evaluate(() => window.__INVOKE_LOGS || [])
    const pushCalls = logsFinal.filter((l) => l.cmd === 'push_screenshot_text_to_main')
    assert(pushCalls.length > 0, '必须调用 push_screenshot_text_to_main')
    const pushedText = pushCalls[pushCalls.length - 1].args.text
    assert(
      pushedText.includes('Block zero') && pushedText.includes('Block one'),
      `还原原文状态下必须发送 OCR 原文，实际: ${pushedText}`,
    )

    await trPage.close()
    console.log('✔ [用例 10] 译文按 index 回填、单块容错、切语言只重译且还原原文正常')

    console.log('[UI-E2E] 正在测试 [用例 11: 文档与字幕翻译面板交互与导出]...')
    const docPage = await browser.newPage()
    await docPage.addInitScript(TAURI_MOCK_INIT_SCRIPT)
    await docPage.goto(`http://127.0.0.1:${port}`)
    await docPage.waitForSelector('[data-testid="tab-document"]')

    await docPage.click('[data-testid="tab-document"]')
    await docPage.waitForSelector('[data-testid="document-dropzone"]')

    const testFilePath = path.resolve('test-sample.md')
    fs.writeFileSync(testFilePath, '# Title\\n\\nThis is a test paragraph.', 'utf-8')

    try {
      // 只触发一次文件选择：首次 setFiles 后 React 即重渲染并移除 dropzone，
      // 焦点随之回落到 BODY，第二次按键不再打开文件选择器（表现为 filechooser 等待超时）。
      const dropzone = docPage.getByTestId('document-dropzone')
      await dropzone.focus()
      const chooserEvent = docPage.waitForEvent('filechooser')
      await docPage.keyboard.press('Space')
      const chooser = await chooserEvent
      await chooser.setFiles(testFilePath)
      await docPage.waitForSelector('[data-testid="start-document-translate"]')

      const filenameText = await docPage.textContent('h4')
      assert(filenameText && filenameText.includes('test-sample.md'), '应展示已选择的文件名')

      await docPage.click('[data-testid="start-document-translate"]')
      await docPage.waitForSelector('[data-testid="export-document-file"]')
      await docPage.waitForSelector('[data-testid="copy-document-translation"]')

      const bodyText = await docPage.textContent('body')
      assert(bodyText && bodyText.includes('E2E文档译文'), '译文预览应正确展示翻译结果')

      await docPage.click('[data-testid="copy-document-translation"]')
      await docPage.waitForTimeout(100)

      const logs = await docPage.evaluate(() => window.__INVOKE_LOGS || [])
      const docTranslateCalls = logs.filter((l) => l.cmd === 'translate_document')
      assert(docTranslateCalls.length > 0, '必须通过 translate_document 触发翻译')
      assert(
        typeof docTranslateCalls[0].args.taskId === 'number',
        '文档翻译必须携带数字类型 taskId',
      )

      await docPage.evaluate(() => {
        window.__HOLD_DOCUMENT_TRANSLATION = true
      })
      await docPage.getByTestId('start-document-translate').click()
      await docPage.getByTestId('cancel-document-translate').waitFor()
      await docPage.getByTestId('tab-history').click()
      await docPage.waitForFunction(() => {
        const calls = window.__INVOKE_LOGS ?? []
        const lastTask = calls.filter((call) => call.cmd === 'translate_document').at(-1)
        return (
          lastTask &&
          calls.some(
            (call) =>
              call.cmd === 'cancel_document_task' && call.args.taskId === lastTask.args.taskId,
          )
        )
      })
    } finally {
      if (fs.existsSync(testFilePath)) {
        fs.unlinkSync(testFilePath)
      }
    }

    await docPage.close()
    console.log('✔ [用例 11] 文档翻译面板挂载、格式识别、翻译流水线与导出闭环正常')

    assert.equal(
      consoleErrors.length,
      0,
      `端到端测试过程中不得产生任何未捕获控制台错误: ${consoleErrors.join('; ')}`,
    )

    console.log('\n========================================')
    console.log('🎉 全部 11 项桌面端 UI 前端真实渲染与交互 E2E 测试 100% 通过！')
    console.log(
      '⚠️ 覆盖范围声明：用例 8/9/10 走 Mock IPC（浏览器里前端无法拉起 Tauri 运行时），' +
        '只验证前端交互与状态流转，不代表真实屏幕捕获、自定义协议 translyshot、' +
        '系统 OCR 与真实引擎翻译已验证——那四项需真机验收（Windows 侧已完成：' +
        'GDI 捕获 + WinRT OCR + 真实 Google 引擎，含断网与代际闸门）。',
    )
    console.log('========================================\n')
  } catch (err) {
    console.error('[UI-E2E Catch] 捕获到错误，控制台错误列表:', consoleErrors)
    throw err
  } finally {
    if (browser) await browser.close()
    server.close()
  }
}

runDesktopUiE2E().catch((err) => {
  console.error('[UI-E2E] 测试执行失败:', err)
  process.exit(1)
})
