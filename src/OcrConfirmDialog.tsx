import { useDialogFocus } from './utils/useDialogFocus'
import type { I18nSchema } from './i18n'

const OCR_DIALOG_TITLE_ID = 'transly-ocr-dialog-title'
const OCR_DIALOG_DESC_ID = 'transly-ocr-dialog-desc'

interface OcrConfirmDialogProps {
  open: boolean
  sourceTextLength: number
  t: I18nSchema
  onClose: () => void
  onConfirm: () => void
}

export function OcrConfirmDialog({
  open,
  sourceTextLength,
  t,
  onClose,
  onConfirm,
}: OcrConfirmDialogProps) {
  const dialogRef = useDialogFocus(open, onClose)

  if (!open) return null

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 backdrop-blur-sm p-4">
      <div
        ref={dialogRef}
        role="alertdialog"
        aria-modal="true"
        aria-labelledby={OCR_DIALOG_TITLE_ID}
        aria-describedby={OCR_DIALOG_DESC_ID}
        tabIndex={-1}
        className="flex w-full max-w-sm flex-col gap-4 rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 shadow-xl"
      >
        <h3
          id={OCR_DIALOG_TITLE_ID}
          className="text-sm font-semibold text-slate-800 dark:text-slate-100"
        >
          {t.translation.ocrOverwriteTitle}
        </h3>
        <p
          id={OCR_DIALOG_DESC_ID}
          className="text-xs leading-relaxed text-slate-500 dark:text-slate-400"
        >
          {t.translation.ocrOverwriteDesc.replace('{n}', String(sourceTextLength))}
        </p>
        <div className="flex items-center justify-end gap-2 border-t border-slate-100 dark:border-slate-800 pt-3">
          <button
            onClick={onClose}
            className="rounded-lg px-3 py-1.5 text-xs font-medium text-slate-600 dark:text-slate-300 transition-colors hover:bg-slate-100 dark:hover:bg-slate-800"
          >
            {t.task.btnCancel}
          </button>
          <button
            onClick={onConfirm}
            className="rounded-lg bg-indigo-600 px-3.5 py-1.5 text-xs font-medium text-white shadow-sm transition-colors hover:bg-indigo-700"
          >
            {t.translation.ocrOverwriteConfirm}
          </button>
        </div>
      </div>
    </div>
  )
}
