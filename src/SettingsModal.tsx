import { Settings, X, Activity } from 'lucide-react'
import { commands } from './bindings'
import type { GlossaryTermDto, OfflineEngineStatusDto, ProxyMode, ServerStatus } from './bindings'
import type { I18nSchema, Locale } from './i18n'
import { UpdateSection } from './UpdateSection'
import { GlossarySection } from './GlossarySection'
import { CredentialsSection } from './CredentialsSection'
import ShortcutRecorder from './ShortcutRecorder'
import { useDialogFocus } from './utils/useDialogFocus'
import {
  parseLlmStylePreference,
  THEME_VALUES,
  type LlmStylePreference,
  type ThemePreference,
} from './utils/prefs'

const SETTINGS_DIALOG_TITLE_ID = 'transly-settings-dialog-title'

export interface EngineTestResult {
  state: 'testing' | 'success' | 'error'
  message: string
}

interface SettingsModalProps {
  open: boolean
  onClose: () => void
  locale: Locale
  t: I18nSchema
  theme: ThemePreference
  setTheme: (mode: ThemePreference) => void
  // 凭据与模型配置
  deeplKey: string
  setDeeplKey: (v: string) => void
  deeplConfigured: boolean
  deepseekKey: string
  setDeepseekKey: (v: string) => void
  deepseekConfigured: boolean
  openaiKey: string
  setOpenaiKey: (v: string) => void
  openaiConfigured: boolean
  showDeeplKey: boolean
  setShowDeeplKey: (v: boolean) => void
  showDeepseekKey: boolean
  setShowDeepseekKey: (v: boolean) => void
  showOpenaiKey: boolean
  setShowOpenaiKey: (v: boolean) => void
  deepseekBaseUrl: string
  setDeepseekBaseUrl: (v: string) => void
  deepseekModel: string
  setDeepseekModel: (v: string) => void
  openaiBaseUrl: string
  setOpenaiBaseUrl: (v: string) => void
  openaiModel: string
  setOpenaiModel: (v: string) => void
  engineTestStatus: Record<string, EngineTestResult>
  handleTestEngine: (engineId: string) => void
  handleDeleteKey: (engineId: string) => void
  handleSaveKeys: () => void
  // 快捷键
  customShortcut: string
  setCustomShortcut: (v: string) => void
  handleSaveShortcut: () => Promise<void>
  shortcutConflict: string
  customReplaceShortcut: string
  setCustomReplaceShortcut: (v: string) => void
  handleSaveReplaceShortcut: () => Promise<void>
  replaceShortcutConflict: string
  customScreenshotShortcut: string
  setCustomScreenshotShortcut: (v: string) => void
  handleSaveScreenshotShortcut: () => Promise<void>
  screenshotShortcutConflict: string
  // 划词替换与风格
  preferredReplaceEngine: string
  handleSavePreferredReplaceEngine: (v: string) => void
  llmStyle: LlmStylePreference
  setLlmStyle: (v: LlmStylePreference) => void
  // 网络代理
  proxyMode: ProxyMode
  setProxyMode: (v: ProxyMode) => void
  proxyUrl: string
  setProxyUrl: (v: string) => void
  proxySaving: boolean
  handleSaveProxyConfig: (mode: ProxyMode, url: string) => void
  handleTestProxy: () => void
  proxyTestStatus: EngineTestResult | null
  // 剪贴板与服务状态
  clipboardMonitor: boolean
  handleToggleClipboardMonitor: (e: React.ChangeEvent<HTMLInputElement>) => Promise<void>
  handleRotateToken: () => void
  rotatingToken: boolean
  serverStatus: ServerStatus | null
  offlineStatus: OfflineEngineStatusDto | null
  // 缓存
  cacheEnabled: boolean
  handleToggleCacheEnabled: (e: React.ChangeEvent<HTMLInputElement>) => Promise<void>
  // 术语库
  glossaryList: GlossaryTermDto[]
  glossarySearch: string
  glossarySource: string
  glossaryTarget: string
  glossaryMatchCase: boolean
  setGlossarySearch: (v: string) => void
  setGlossarySource: (v: string) => void
  setGlossaryTarget: (v: string) => void
  setGlossaryMatchCase: (v: boolean) => void
  handleAddGlossary: () => void
  handleDeleteGlossary: (source: string) => void
  loadGlossaryList: () => void
  // 状态提示
  saveStatus: string | null
  saveStatusIsError: boolean
  setSaveStatus: (msg: string | null, isError?: boolean, ttlMs?: number) => void
}

export function SettingsModal({
  open,
  onClose,
  locale,
  t,
  theme,
  setTheme,
  deeplKey,
  setDeeplKey,
  deeplConfigured,
  deepseekKey,
  setDeepseekKey,
  deepseekConfigured,
  openaiKey,
  setOpenaiKey,
  openaiConfigured,
  showDeeplKey,
  setShowDeeplKey,
  showDeepseekKey,
  setShowDeepseekKey,
  showOpenaiKey,
  setShowOpenaiKey,
  deepseekBaseUrl,
  setDeepseekBaseUrl,
  deepseekModel,
  setDeepseekModel,
  openaiBaseUrl,
  setOpenaiBaseUrl,
  openaiModel,
  setOpenaiModel,
  engineTestStatus,
  handleTestEngine,
  handleDeleteKey,
  handleSaveKeys,
  customShortcut,
  setCustomShortcut,
  handleSaveShortcut,
  shortcutConflict,
  customReplaceShortcut,
  setCustomReplaceShortcut,
  handleSaveReplaceShortcut,
  replaceShortcutConflict,
  customScreenshotShortcut,
  setCustomScreenshotShortcut,
  handleSaveScreenshotShortcut,
  screenshotShortcutConflict,
  preferredReplaceEngine,
  handleSavePreferredReplaceEngine,
  llmStyle,
  setLlmStyle,
  proxyMode,
  setProxyMode,
  proxyUrl,
  setProxyUrl,
  proxySaving,
  handleSaveProxyConfig,
  handleTestProxy,
  proxyTestStatus,
  clipboardMonitor,
  handleToggleClipboardMonitor,
  handleRotateToken,
  rotatingToken,
  serverStatus,
  offlineStatus,
  cacheEnabled,
  handleToggleCacheEnabled,
  glossaryList,
  glossarySearch,
  glossarySource,
  glossaryTarget,
  glossaryMatchCase,
  setGlossarySearch,
  setGlossarySource,
  setGlossaryTarget,
  setGlossaryMatchCase,
  handleAddGlossary,
  handleDeleteGlossary,
  loadGlossaryList,
  saveStatus,
  saveStatusIsError,
  setSaveStatus,
}: SettingsModalProps) {
  const settingsDialogRef = useDialogFocus(open, onClose)

  if (!open) return null

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 backdrop-blur-sm p-4">
      <div
        ref={settingsDialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby={SETTINGS_DIALOG_TITLE_ID}
        tabIndex={-1}
        className="flex max-h-[85vh] w-[480px] flex-col rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 shadow-xl"
      >
        <div className="flex items-center justify-between border-b border-slate-100 dark:border-slate-800 pb-3 shrink-0">
          <div className="flex items-center gap-2">
            <Settings className="h-4 w-4 text-indigo-600 dark:text-indigo-400" />
            <h3
              id={SETTINGS_DIALOG_TITLE_ID}
              className="font-semibold text-slate-800 dark:text-slate-100 text-sm"
            >
              {t.settings.title}
            </h3>
          </div>
          <button
            onClick={onClose}
            aria-label={t.translation.btnClose}
            className="rounded p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-slate-600 dark:hover:text-slate-300"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="mt-4 flex flex-1 flex-col gap-4 overflow-y-auto pr-1 text-xs">
          {/* 外观主题设置 */}
          <div className="flex items-center justify-between rounded-lg bg-slate-50 dark:bg-slate-800/80 p-3 border border-slate-100 dark:border-slate-800">
            <span className="font-medium text-slate-700 dark:text-slate-200">
              {t.settings.themeTitle}
            </span>
            <div className="flex items-center gap-1">
              {THEME_VALUES.map((mode) => (
                <button
                  key={mode}
                  onClick={() => setTheme(mode)}
                  className={`rounded px-2.5 py-1 text-xs font-medium transition-colors ${
                    theme === mode
                      ? 'bg-indigo-600 text-white'
                      : 'bg-white dark:bg-slate-700 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-600 border border-slate-200 dark:border-slate-600'
                  }`}
                >
                  {mode === 'light'
                    ? t.settings.themeLight
                    : mode === 'dark'
                      ? t.settings.themeDark
                      : t.settings.themeSystem}
                </button>
              ))}
            </div>
          </div>

          {/* API 密钥管理 */}
          <CredentialsSection
            t={t}
            deeplKey={deeplKey}
            setDeeplKey={setDeeplKey}
            deeplConfigured={deeplConfigured}
            deepseekKey={deepseekKey}
            setDeepseekKey={setDeepseekKey}
            deepseekConfigured={deepseekConfigured}
            openaiKey={openaiKey}
            setOpenaiKey={setOpenaiKey}
            openaiConfigured={openaiConfigured}
            showDeeplKey={showDeeplKey}
            setShowDeeplKey={setShowDeeplKey}
            showDeepseekKey={showDeepseekKey}
            setShowDeepseekKey={setShowDeepseekKey}
            showOpenaiKey={showOpenaiKey}
            setShowOpenaiKey={setShowOpenaiKey}
            deepseekBaseUrl={deepseekBaseUrl}
            setDeepseekBaseUrl={setDeepseekBaseUrl}
            deepseekModel={deepseekModel}
            setDeepseekModel={setDeepseekModel}
            openaiBaseUrl={openaiBaseUrl}
            setOpenaiBaseUrl={setOpenaiBaseUrl}
            openaiModel={openaiModel}
            setOpenaiModel={setOpenaiModel}
            engineTestStatus={engineTestStatus}
            handleTestEngine={handleTestEngine}
            handleDeleteKey={handleDeleteKey}
            handleSaveKeys={handleSaveKeys}
          />

          {/* 全局划词快捷键设置 */}
          <div className="flex flex-col gap-2 rounded-lg bg-slate-50 dark:bg-slate-800/60 p-3 border border-slate-100 dark:border-slate-800">
            <div>
              <div className="font-medium text-slate-700 dark:text-slate-200">
                {t.settings.shortcutTitle}
              </div>
              <div className="text-[11px] text-slate-400">{t.settings.shortcutDesc}</div>
            </div>
            <ShortcutRecorder
              value={customShortcut}
              onChange={setCustomShortcut}
              onSave={handleSaveShortcut}
              t={t}
            />
            {shortcutConflict && (
              <div role="alert" className="text-[11px] text-amber-700 dark:text-amber-400">
                {t.settings.shortcutRegisterFailed}: {shortcutConflict}
              </div>
            )}
          </div>

          {/* 划词原地替换快捷键设置 */}
          <div className="flex flex-col gap-2 rounded-lg bg-slate-50 dark:bg-slate-800/60 p-3 border border-slate-100 dark:border-slate-800">
            <div>
              <div className="font-medium text-slate-700 dark:text-slate-200">
                {t.settings.replaceShortcutTitle}
              </div>
              <div className="text-[11px] text-slate-400">{t.settings.replaceShortcutDesc}</div>
            </div>
            <ShortcutRecorder
              value={customReplaceShortcut}
              onChange={setCustomReplaceShortcut}
              onSave={handleSaveReplaceShortcut}
              t={t}
            />
            {replaceShortcutConflict && (
              <div role="alert" className="text-[11px] text-amber-700 dark:text-amber-400">
                {t.settings.shortcutRegisterFailed}: {replaceShortcutConflict}
              </div>
            )}
          </div>

          {/* 截图翻译快捷键设置 */}
          <div className="flex flex-col gap-2 rounded-lg bg-slate-50 dark:bg-slate-800/60 p-3 border border-slate-100 dark:border-slate-800">
            <div>
              <div className="font-medium text-slate-700 dark:text-slate-200">
                {t.translation.screenshotShortcutTitle}
              </div>
              <div className="text-[11px] text-slate-400">
                {t.translation.screenshotShortcutDesc}
              </div>
            </div>
            <ShortcutRecorder
              value={customScreenshotShortcut}
              onChange={setCustomScreenshotShortcut}
              onSave={handleSaveScreenshotShortcut}
              t={t}
            />
            {screenshotShortcutConflict && (
              <div role="alert" className="text-[11px] text-amber-700 dark:text-amber-400">
                {t.settings.shortcutRegisterFailed}: {screenshotShortcutConflict}
              </div>
            )}
          </div>

          {/* 划词原地替换首选引擎设置 */}
          <div className="flex items-center justify-between rounded-lg bg-slate-50 dark:bg-slate-800/60 p-3 border border-slate-100 dark:border-slate-800">
            <div>
              <div className="font-medium text-slate-700 dark:text-slate-200">
                {t.settings.preferredReplaceEngine}
              </div>
              <div className="text-[11px] text-slate-400">
                {t.settings.preferredReplaceEngineDesc}
              </div>
            </div>
            <select
              value={preferredReplaceEngine}
              onChange={(e) => handleSavePreferredReplaceEngine(e.target.value)}
              className="rounded border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-2 py-1 text-xs text-slate-700 dark:text-slate-200 outline-none focus:border-indigo-500 cursor-pointer"
            >
              <option value="google">{t.translation.engineGoogle}</option>
              <option value="offline">{t.translation.engineOffline}</option>
              <option value="deepl">{t.translation.engineDeepl}</option>
              <option value="deepseek">{t.translation.engineDeepseek}</option>
              <option value="openai">{t.translation.engineOpenai}</option>
            </select>
          </div>

          {/* LLM 风格偏好设置 */}
          <div className="flex items-center justify-between rounded-lg bg-slate-50 dark:bg-slate-800/60 p-3 border border-slate-100 dark:border-slate-800">
            <div>
              <div className="font-medium text-slate-700 dark:text-slate-200">
                {t.settings.llmStyleTitle}
              </div>
              <div className="text-[11px] text-slate-400">
                {llmStyle === 'general' && t.settings.llmStyleGeneral}
                {llmStyle === 'academic' && t.settings.llmStyleAcademic}
                {llmStyle === 'literary' && t.settings.llmStyleLiterary}
                {llmStyle === 'business' && t.settings.llmStyleBusiness}
              </div>
            </div>
            <select
              value={llmStyle}
              onChange={(e) => {
                const val = parseLlmStylePreference(e.target.value)
                setLlmStyle(val)
                localStorage.setItem('transly_llm_style', val)
                commands.saveLlmStyle(val).catch((err) => {
                  console.warn('[Transly] 保存 LLM 风格到后端失败:', err)
                })
              }}
              className="rounded border border-slate-200 bg-white dark:bg-slate-800 px-2.5 py-1 text-xs text-slate-700 dark:text-slate-200 outline-none focus:border-indigo-500 cursor-pointer"
            >
              <option value="general">{t.settings.llmStyleGeneral}</option>
              <option value="academic">{t.settings.llmStyleAcademic}</option>
              <option value="literary">{t.settings.llmStyleLiterary}</option>
              <option value="business">{t.settings.llmStyleBusiness}</option>
            </select>
          </div>

          {/* 网络代理设置 */}
          <div className="flex flex-col gap-2 rounded-lg bg-slate-50 dark:bg-slate-800/60 p-3 border border-slate-100 dark:border-slate-800">
            <div className="flex items-center justify-between">
              <div>
                <div className="font-medium text-slate-700 dark:text-slate-200">
                  {t.settings.proxyTitle}
                </div>
                <div className="text-[11px] text-slate-400">{t.settings.proxyDesc}</div>
              </div>
              <select
                value={proxyMode}
                onChange={(e) => {
                  const newMode = e.target.value as ProxyMode
                  setProxyMode(newMode)
                  if (newMode !== 'manual') {
                    handleSaveProxyConfig(newMode, proxyUrl)
                  }
                }}
                className="rounded border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-2 py-1 text-xs text-slate-700 dark:text-slate-200 outline-none focus:border-indigo-500 cursor-pointer"
              >
                <option value="auto">{t.settings.proxyModeAuto}</option>
                <option value="system">{t.settings.proxyModeSystem}</option>
                <option value="manual">{t.settings.proxyModeManual}</option>
                <option value="none">{t.settings.proxyModeNone}</option>
              </select>
            </div>
            {proxyMode === 'manual' && (
              <div className="mt-1 flex items-center gap-2">
                <input
                  type="text"
                  value={proxyUrl}
                  onChange={(e) => setProxyUrl(e.target.value)}
                  placeholder={t.settings.proxyUrlPlaceholder}
                  className="flex-1 rounded border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-2.5 py-1 text-xs text-slate-700 dark:text-slate-200 outline-none focus:border-indigo-500 font-mono"
                />
                <button
                  onClick={() => handleSaveProxyConfig('manual', proxyUrl)}
                  disabled={proxySaving || !proxyUrl.trim()}
                  className="rounded bg-indigo-600 px-3 py-1 text-xs font-medium text-white hover:bg-indigo-700 disabled:opacity-50 transition-colors"
                >
                  {proxySaving ? '...' : t.settings.btnSaveProxy}
                </button>
              </div>
            )}
            <div className="flex items-center justify-between pt-1 min-h-[16px]">
              <button
                type="button"
                onClick={handleTestProxy}
                disabled={proxyTestStatus?.state === 'testing'}
                className="flex items-center gap-1 text-[11px] text-indigo-600 dark:text-indigo-400 hover:underline disabled:opacity-50"
              >
                <Activity
                  className={`h-3 w-3 ${proxyTestStatus?.state === 'testing' ? 'animate-spin' : ''}`}
                />
                <span>
                  {proxyTestStatus?.state === 'testing'
                    ? t.settings.testingConnection
                    : t.settings.testConnection}
                </span>
              </button>
              {proxyTestStatus && (
                <span
                  className={`text-[10px] ${proxyTestStatus.state === 'success' ? 'text-emerald-600 dark:text-emerald-400' : 'text-rose-600 dark:text-rose-400'}`}
                >
                  {proxyTestStatus.message}
                </span>
              )}
            </div>
          </div>

          {/* 剪贴板监听开关 */}
          <div className="flex items-center justify-between rounded-lg bg-slate-50 dark:bg-slate-800/60 p-3 border border-slate-100 dark:border-slate-800">
            <div>
              <div className="font-medium text-slate-700 dark:text-slate-200">
                {t.settings.clipboardMonitorLabel}
              </div>
              <div className="text-[11px] text-slate-400">{t.settings.clipboardMonitorDesc}</div>
            </div>
            <input
              type="checkbox"
              checked={clipboardMonitor}
              onChange={handleToggleClipboardMonitor}
              className="h-4 w-4 rounded text-indigo-600 focus:ring-indigo-500 cursor-pointer"
            />
          </div>

          {/* 插件通信 Token 轮换管理 */}
          <div className="flex flex-col gap-2 rounded-lg bg-slate-50 dark:bg-slate-800/60 p-3 border border-slate-100 dark:border-slate-800">
            <div className="flex items-center justify-between">
              <div>
                <div className="font-medium text-slate-700 dark:text-slate-200">
                  {t.settings.tokenRotateTitle}
                </div>
                <div className="text-[11px] text-slate-400">{t.settings.tokenRotateDesc}</div>
              </div>
              <button
                onClick={handleRotateToken}
                disabled={rotatingToken}
                className="rounded border border-indigo-200 dark:border-indigo-800 bg-indigo-50 dark:bg-indigo-950/60 px-2.5 py-1 text-[11px] font-medium text-indigo-600 dark:text-indigo-400 hover:bg-indigo-100 dark:hover:bg-indigo-900/60 disabled:opacity-50"
              >
                {t.settings.btnRotateToken}
              </button>
            </div>
            <div className="flex items-center justify-between border-t border-slate-200 dark:border-slate-700 pt-2">
              <div className="text-[11px] text-slate-500 dark:text-slate-400">
                {t.settings.serverStatusTitle}
              </div>
              <span
                className={
                  serverStatus?.state === 'running'
                    ? 'text-[11px] font-medium text-emerald-600 dark:text-emerald-400'
                    : serverStatus?.state === 'failed'
                      ? 'text-[11px] font-medium text-rose-600 dark:text-rose-400'
                      : 'text-[11px] text-slate-400'
                }
              >
                {serverStatus?.state === 'running'
                  ? t.settings.serverStatusRunning
                  : serverStatus?.state === 'failed'
                    ? t.settings.serverStatusFailed
                    : t.settings.serverStatusStarting}
              </span>
            </div>
            {serverStatus?.state === 'failed' && (
              <div className="rounded bg-rose-50 dark:bg-rose-950/50 border border-rose-200 dark:border-rose-900/60 px-2 py-1 text-[11px] leading-snug text-rose-600 dark:text-rose-400">
                {serverStatus.reason}
              </div>
            )}
          </div>

          {/* 纯本地离线引擎与模型 */}
          <div className="flex flex-col gap-2 rounded-lg bg-slate-50 dark:bg-slate-800/60 p-3 border border-slate-100 dark:border-slate-800">
            <div className="flex items-center justify-between">
              <div>
                <div className="font-medium text-slate-700 dark:text-slate-200">
                  {t.settings.offlineSectionTitle}
                </div>
                <div className="text-[11px] text-slate-400">{t.settings.offlineSectionDesc}</div>
              </div>
            </div>

            <div className="flex flex-col gap-1.5 pt-1 text-[11px]">
              <div className="flex items-center justify-between">
                <span className="text-slate-500 dark:text-slate-400">
                  {t.settings.offlineLexiconCount.replace(
                    '{n}',
                    String(offlineStatus?.lexicon_entries_count || 100),
                  )}
                </span>
                <span className="inline-flex items-center text-emerald-600 dark:text-emerald-400 font-medium">
                  {t.settings.offlineStatusReady}
                </span>
              </div>

              <div className="flex items-center justify-between">
                <span className="text-slate-500 dark:text-slate-400">
                  {offlineStatus?.has_local_model
                    ? t.settings.offlineModelDetected.replace(
                        '{name}',
                        offlineStatus.local_model_name || '',
                      )
                    : t.settings.offlineModelNotDetected}
                </span>
                <span
                  className={
                    offlineStatus?.has_local_model
                      ? 'text-emerald-600 dark:text-emerald-400 font-medium'
                      : 'text-slate-400'
                  }
                >
                  {offlineStatus?.has_local_model
                    ? t.settings.offlineModelLoaded
                    : t.settings.offlineLexiconOnly}
                </span>
              </div>

              {offlineStatus?.model_dir && (
                <div className="mt-1 flex flex-col gap-1">
                  <span className="text-[10px] text-slate-400">
                    {t.settings.offlineModelDirLabel}
                  </span>
                  <code className="block rounded bg-slate-100 dark:bg-slate-900 px-2 py-1 font-mono text-[10px] text-slate-600 dark:text-slate-300 break-all select-all">
                    {offlineStatus.model_dir}
                  </code>
                </div>
              )}
            </div>
          </div>

          {/* 软件更新 */}
          <UpdateSection locale={locale} />

          {/* 缓存数据管理 */}
          <div className="flex flex-col gap-2 rounded-lg bg-slate-50 dark:bg-slate-800/60 p-3 border border-slate-100 dark:border-slate-800">
            <div className="flex items-center justify-between">
              <div>
                <div className="font-medium text-slate-700 dark:text-slate-200">
                  {t.settings.cachePersistTitle}
                </div>
                <div className="text-[11px] text-slate-400">{t.settings.cachePersistDesc}</div>
              </div>
              <input
                type="checkbox"
                checked={cacheEnabled}
                onChange={handleToggleCacheEnabled}
                className="h-4 w-4 rounded text-indigo-600 focus:ring-indigo-500 cursor-pointer"
              />
            </div>
            <div className="flex items-center justify-between border-t border-slate-200 dark:border-slate-700 pt-2 mt-1">
              <div>
                <div className="font-medium text-slate-700 dark:text-slate-200">
                  {t.settings.cacheClearTitle}
                </div>
                <div className="text-[11px] text-slate-400">{t.settings.cacheClearDesc}</div>
              </div>
              <button
                onClick={async () => {
                  try {
                    const res = await commands.clearCache()
                    if (res.status === 'ok') {
                      setSaveStatus(
                        t.settings.statusCacheCleared.replace('{n}', String(res.data)),
                        false,
                        2000,
                      )
                    } else {
                      setSaveStatus(res.error, true, 2000)
                    }
                  } catch (err) {
                    setSaveStatus(
                      err instanceof Error && err.message
                        ? err.message
                        : t.settings.statusCacheClearFailed,
                      true,
                      2000,
                    )
                  }
                }}
                className="rounded border border-rose-200 dark:border-rose-900/60 bg-rose-50 dark:bg-rose-950/50 px-2.5 py-1 text-[11px] font-medium text-rose-600 dark:text-rose-400 hover:bg-rose-100 dark:hover:bg-rose-900/50"
              >
                {t.settings.btnClearCache}
              </button>
            </div>
          </div>

          <GlossarySection
            t={t}
            glossaryList={glossaryList}
            glossarySearch={glossarySearch}
            glossarySource={glossarySource}
            glossaryTarget={glossaryTarget}
            glossaryMatchCase={glossaryMatchCase}
            setGlossarySearch={setGlossarySearch}
            setGlossarySource={setGlossarySource}
            setGlossaryTarget={setGlossaryTarget}
            setGlossaryMatchCase={setGlossaryMatchCase}
            handleAddGlossary={handleAddGlossary}
            handleDeleteGlossary={handleDeleteGlossary}
            loadGlossaryList={loadGlossaryList}
            onMessage={(message, isError) => {
              setSaveStatus(message, isError)
              setTimeout(() => setSaveStatus(null), 3000)
            }}
          />

          {saveStatus && (
            <div
              role={saveStatusIsError ? 'alert' : 'status'}
              className={`rounded border p-2 text-center font-medium ${
                saveStatusIsError
                  ? 'bg-rose-50 dark:bg-rose-950/50 border-rose-200 dark:border-rose-900/60 text-rose-600 dark:text-rose-400'
                  : 'bg-emerald-50 dark:bg-emerald-950/50 border-emerald-200 dark:border-emerald-900/60 text-emerald-700 dark:text-emerald-400'
              }`}
            >
              {saveStatus}
            </div>
          )}
        </div>
      </div>
    </div>
  )
}
