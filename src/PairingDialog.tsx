import { Key } from 'lucide-react'
import { useDialogFocus } from './utils/useDialogFocus'
import type { I18nSchema } from './i18n'

const PAIRING_DIALOG_TITLE_ID = 'transly-pairing-dialog-title'

export interface PairingRequestState {
  sessionId: string
  browserHint?: string
  countdown: number
}

interface PairingDialogProps {
  request: PairingRequestState | null
  busy: boolean
  error: string | null
  t: I18nSchema
  onApprove: (sessionId: string) => void
  onReject: (sessionId: string) => void
  onClose: () => void
}

export function PairingDialog({
  request,
  busy,
  error,
  t,
  onApprove,
  onReject,
  onClose,
}: PairingDialogProps) {
  const dialogRef = useDialogFocus(request !== null, onClose)

  if (!request) return null

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 backdrop-blur-xs p-4 animate-in fade-in duration-200">
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby={PAIRING_DIALOG_TITLE_ID}
        tabIndex={-1}
        className="w-full max-w-sm rounded-xl bg-white dark:bg-slate-900 p-5 shadow-2xl border border-indigo-100 dark:border-indigo-900 flex flex-col gap-4"
      >
        <div className="flex items-start gap-3">
          <div className="rounded-full bg-indigo-50 dark:bg-indigo-950/60 p-2 text-indigo-600 dark:text-indigo-400">
            <Key className="h-6 w-6" />
          </div>
          <div className="flex-1">
            <h3
              id={PAIRING_DIALOG_TITLE_ID}
              className="font-semibold text-slate-800 dark:text-slate-100 text-sm"
            >
              {t.app.pairingModalTitle}
            </h3>
            <p className="text-xs text-slate-500 dark:text-slate-400 mt-1 leading-relaxed">
              {t.app.pairingModalDesc}
            </p>
            {request.browserHint && (
              <p className="text-[11px] text-slate-400 mt-1">
                {t.app.pairingBrowserLabel}
                <span className="font-medium text-slate-600">{request.browserHint}</span>
              </p>
            )}
          </div>
        </div>

        {error && (
          <div
            role="alert"
            className="rounded bg-rose-50 border border-rose-200 px-2 py-1 text-[11px] leading-snug text-rose-600"
          >
            {error}
          </div>
        )}

        <div className="flex items-center justify-end gap-2 pt-2 border-t border-slate-100">
          <button
            onClick={() => onReject(request.sessionId)}
            disabled={busy}
            className="rounded-lg px-3 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-100 transition-colors disabled:opacity-50"
          >
            {t.app.pairingReject}
          </button>
          <button
            onClick={() => onApprove(request.sessionId)}
            disabled={busy}
            className="rounded-lg bg-indigo-600 px-3.5 py-1.5 text-xs font-medium text-white shadow-sm hover:bg-indigo-700 transition-colors flex items-center gap-1.5 disabled:opacity-50"
          >
            <span>{t.app.pairingAllow}</span>
            <span className="text-[10px] bg-indigo-700/60 rounded px-1">
              {request.countdown}
              {t.app.pairingExpiresIn}
            </span>
          </button>
        </div>
      </div>
    </div>
  )
}
