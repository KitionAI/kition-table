import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent,
} from 'react'
import { useTranslation } from 'react-i18next'
import { ChevronLeftIcon as ChevronLeft, ChevronRightIcon as ChevronRight, CopyIcon as Copy, DownloadIcon as Download, RefreshCcwIcon as RefreshCcw, RotateCcwIcon as RotateCcw, RotateCwIcon as RotateCw, XIcon as X, ZoomInIcon as ZoomIn, ZoomOutIcon as ZoomOut } from '@kition/tessera/icons/react'
import { ContextMenu, IconButton, MenuItem, Modal, ModalContent, ModalTitle } from '@kition/base/editor'
import { Gallery, type IconComponent } from '@kition/tessera/ui'
import type { DataAttachment } from '../../types/dataDocument'
import { resolveTableFileURL, useTableHost, useTableNotify, type TableHost } from '../ports/TableHost'
import { findImageLikeString } from '../lib/tableEditorShared'
import { cn } from '../../../lib/cn'

const MIN_SCALE = 0.25
const MAX_SCALE = 5
const SCALE_STEP = 0.25

function resolveAttachment(host: TableHost, attachment: DataAttachment | null) {
  if (!attachment) return ''
  const raw = findImageLikeString(attachment)
  return raw ? resolveTableFileURL(host, raw) : ''
}

export function AttachmentPreviewModal({
  open,
  items,
  index,
  onClose,
  onIndexChange,
}: {
  open: boolean
  items: DataAttachment[]
  index: number
  onClose: () => void
  onIndexChange: (index: number) => void
}) {
  const { t } = useTranslation('table')
  const host = useTableHost()
  const notify = useTableNotify()
  const copyImageToClipboard = host.copyImageToClipboard
  const total = items.length
  const safeIndex = total > 0 ? ((index % total) + total) % total : 0
  const active = total > 0 ? items[safeIndex] : null

  const [scale, setScale] = useState(1)
  const [rotation, setRotation] = useState(0)
  const [position, setPosition] = useState({ x: 0, y: 0 })
  const [isDragging, setIsDragging] = useState(false)
  const [imgSize, setImgSize] = useState({ width: 0, height: 0 })
  const [imageContextMenu, setImageContextMenu] = useState<{ x: number; y: number } | null>(null)
  const dragStartRef = useRef({ x: 0, y: 0 })
  const stageRef = useRef<HTMLDivElement>(null)
  const imageRef = useRef<HTMLImageElement>(null)

  // Reset transform when target image switches or modal reopens
  useEffect(() => {
    setScale(1)
    setRotation(0)
    setPosition({ x: 0, y: 0 })
    setImageContextMenu(null)
  }, [safeIndex, open])

  // Track displayed image size for pan bounds
  useEffect(() => {
    const img = imageRef.current
    if (!img || !open) return
    const observer = new ResizeObserver((entries) => {
      for (const entry of entries) {
        const { width, height } = entry.contentRect
        setImgSize({ width, height })
      }
    })
    observer.observe(img)
    return () => observer.disconnect()
  }, [open, safeIndex])

  const constrainPosition = useCallback(
    (p: { x: number; y: number }, s: number) => {
      if (s <= 1 || !imgSize.width || !imgSize.height) return { x: 0, y: 0 }
      const baseW = imgSize.width / s
      const baseH = imgSize.height / s
      const excessW = (baseW * s - baseW) / 2
      const excessH = (baseH * s - baseH) / 2
      return {
        x: Math.max(-excessW, Math.min(excessW, p.x)),
        y: Math.max(-excessH, Math.min(excessH, p.y)),
      }
    },
    [imgSize.width, imgSize.height],
  )

  // Clamp pan when scale shrinks
  useEffect(() => {
    setPosition((prev) => constrainPosition(prev, scale))
  }, [scale, constrainPosition])

  // Wheel zoom (must be non-passive to preventDefault)
  useEffect(() => {
    if (!open) return
    const stage = stageRef.current
    if (!stage) return
    function onWheel(event: WheelEvent) {
      event.preventDefault()
      setScale((prev) =>
        event.deltaY < 0
          ? Math.min(prev + SCALE_STEP, MAX_SCALE)
          : Math.max(prev - SCALE_STEP, MIN_SCALE),
      )
    }
    stage.addEventListener('wheel', onWheel, { passive: false })
    return () => stage.removeEventListener('wheel', onWheel)
  }, [open])

  // The preview's own keys: Left and Right step through the attachments, 1 to 9 go to one. Escape
  // is the Modal's (Tessera's layer stack): it closes the image's menu first, then the preview.
  useEffect(() => {
    if (!open) return
    function onKeyDown(event: KeyboardEvent) {
      if (total <= 1 || event.defaultPrevented) return
      if (event.key === 'ArrowRight') {
        event.preventDefault()
        onIndexChange((safeIndex + 1) % total)
        return
      }
      if (event.key === 'ArrowLeft') {
        event.preventDefault()
        onIndexChange((safeIndex - 1 + total) % total)
        return
      }
      if (/^[1-9]$/.test(event.key)) {
        const target = Number(event.key) - 1
        if (target < total) {
          event.preventDefault()
          onIndexChange(target)
        }
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [open, total, safeIndex, onIndexChange])

  // Drawn only while it shows an attachment (everything below reads it).
  if (!open || !active) return null

  const resolvedSrc = resolveAttachment(host, active)
  const title = active.name || t('attachment.title')

  function handleZoomIn() {
    setScale((prev) => Math.min(prev + SCALE_STEP, MAX_SCALE))
  }
  function handleZoomOut() {
    setScale((prev) => Math.max(prev - SCALE_STEP, MIN_SCALE))
  }
  function handleRotateCw() {
    setRotation((prev) => (prev + 90) % 360)
  }
  function handleRotateCcw() {
    setRotation((prev) => (prev - 90 + 360) % 360)
  }
  function handleReset() {
    setScale(1)
    setRotation(0)
    setPosition({ x: 0, y: 0 })
  }
  function handleDownload() {
    if (!resolvedSrc) return
    const link = document.createElement('a')
    link.href = resolvedSrc
    link.download = title
    link.rel = 'noreferrer'
    link.target = '_blank'
    document.body.appendChild(link)
    link.click()
    link.remove()
  }

  async function handleCopyImage() {
    if (!resolvedSrc || !copyImageToClipboard) return
    setImageContextMenu(null)
    try {
      await copyImageToClipboard(resolvedSrc)
      notify.success(t('attachment.imageCopied'))
    } catch (error) {
      notify.error(t('attachment.imageCopyFailed'), {
        description: error instanceof Error ? error.message : String(error),
      })
    }
  }

  function onMouseDown(event: ReactMouseEvent<HTMLDivElement>) {
    if (scale <= 1) return
    setIsDragging(true)
    dragStartRef.current = {
      x: event.clientX - position.x,
      y: event.clientY - position.y,
    }
  }
  function onMouseMove(event: ReactMouseEvent<HTMLDivElement>) {
    if (!isDragging || scale <= 1) return
    setPosition(
      constrainPosition(
        {
          x: event.clientX - dragStartRef.current.x,
          y: event.clientY - dragStartRef.current.y,
        },
        scale,
      ),
    )
  }
  function endDrag() {
    setIsDragging(false)
  }

  const toolButton = (icon: IconComponent, label: string, testId: string, onClick: () => void) => (
    <IconButton icon={icon} label={label} size="sm" data-testid={testId} onClick={onClick} />
  )

  // A full-window viewer on Tessera's Modal: the focus stays in it, Escape and its close button
  // close it (its image's menu first). Escape here is not the editor's too: in Focus it would leave
  // Focus as well. It has no trigger of its own: as it closes, Tessera gives the keyboard back to
  // what had it as it opened (a gallery card's cover, an attachment in the record drawer), so from
  // the drawer (not modal, it takes only an Escape pressed in it) the next Escape closes the drawer.
  return (
    <Modal open onOpenChange={(next) => (next ? undefined : onClose())}>
      <ModalContent
        size="none"
        hideClose
        className="data-inline-attachment-preview"
        data-testid="attachment-preview-modal"
        aria-label={t('attachment.previewLabel', { name: title })}
        aria-describedby={undefined}
        onKeyDown={(event) => {
          if (event.key === 'Escape') event.preventDefault()
        }}
      >
        <div className="flex h-full w-full flex-col" data-testid="attachment-preview-dialog">
          <header className="relative flex h-14 shrink-0 items-center justify-center px-16">
            {host.canDownload !== false && <IconButton
              icon={Download}
              label={t('attachment.download')}
              size="md"
              className="absolute left-4"
              data-testid="attachment-preview-download"
              onClick={handleDownload}
            />}
            <ModalTitle className="data-inline-attachment-preview-title truncate" data-testid="attachment-preview-title" title={title}>
              {title}
            </ModalTitle>
            <IconButton
              icon={X}
              label={t('attachment.closePreview')}
              size="md"
              className="absolute right-4"
              data-testid="attachment-preview-close"
              onClick={onClose}
            />
          </header>

          <div
            ref={stageRef}
            className="relative flex flex-1 select-none items-center justify-center overflow-hidden px-16"
          >
            {total > 1 ? (
              <IconButton
                icon={ChevronLeft}
                label={t('attachment.previousAttachment')}
                size="lg"
                className="data-inline-attachment-preview-step absolute left-2 top-1/2 z-10 -translate-y-1/2"
                data-testid="attachment-preview-prev"
                onClick={() => onIndexChange((safeIndex - 1 + total) % total)}
              />
            ) : null}

            <div
              className={cn(
                'flex h-full w-full items-center justify-center',
                scale > 1 ? (isDragging ? 'cursor-grabbing' : 'cursor-grab') : 'cursor-default',
              )}
              style={{ touchAction: 'none' }}
              onMouseDown={onMouseDown}
              onMouseMove={onMouseMove}
              onMouseUp={endDrag}
              onMouseLeave={endDrag}
            >
              {resolvedSrc ? (
                <img
                  ref={imageRef}
                  src={resolvedSrc}
                  alt={title}
                  draggable={false}
                  data-testid="attachment-preview-image"
                  className="max-h-full max-w-full select-none"
                  onContextMenu={(event) => {
                    event.preventDefault()
                    event.stopPropagation()
                    if (!copyImageToClipboard) return
                    setImageContextMenu({ x: event.clientX, y: event.clientY })
                  }}
                  style={{
                    transform: `translate(${position.x}px, ${position.y}px) scale(${scale}) rotate(${rotation}deg)`,
                    transition: isDragging ? 'none' : 'transform 0.2s ease-out',
                  }}
                />
              ) : (
                <div className="rounded-md bg-white/5 px-6 py-4 text-sm text-white/70">
                  {title}
                </div>
              )}
            </div>

            {/* The image's own menu, at the pointer, above the preview (a menu in a Modal draws at the end of the page). */}
            <ContextMenu
              at={imageContextMenu}
              onClose={() => setImageContextMenu(null)}
              label={t('attachment.copyImage')}
              testId="attachment-preview-context-menu"
            >
              <MenuItem icon={Copy} label={t('attachment.copyImage')} testId="attachment-preview-copy-image" onSelect={() => void handleCopyImage()} />
            </ContextMenu>

            {total > 1 ? (
              <IconButton
                icon={ChevronRight}
                label={t('attachment.nextAttachment')}
                size="lg"
                className="data-inline-attachment-preview-step absolute right-2 top-1/2 z-10 -translate-y-1/2"
                data-testid="attachment-preview-next"
                onClick={() => onIndexChange((safeIndex + 1) % total)}
              />
            ) : null}

            <div
              className="data-inline-attachment-preview-toolbar pointer-events-auto absolute bottom-4 left-1/2 flex -translate-x-1/2 items-center gap-1 rounded-lg px-3 py-1.5"
              data-testid="attachment-preview-toolbar"
            >
              {toolButton(ZoomOut, t('attachment.zoomOut'), 'attachment-preview-zoom-out', handleZoomOut)}
              <span
                className="min-w-[3rem] text-center text-xs font-medium tabular-nums"
                data-testid="attachment-preview-zoom-percent"
              >
                {Math.round(scale * 100)}%
              </span>
              {toolButton(ZoomIn, t('attachment.zoomIn'), 'attachment-preview-zoom-in', handleZoomIn)}
              <div className="mx-1 h-5 w-px bg-white/20" />
              {toolButton(RotateCcw, t('attachment.rotateCcw'), 'attachment-preview-rotate-ccw', handleRotateCcw)}
              {toolButton(RotateCw, t('attachment.rotateCw'), 'attachment-preview-rotate-cw', handleRotateCw)}
              <div className="mx-1 h-5 w-px bg-white/20" />
              {toolButton(RefreshCcw, t('attachment.reset'), 'attachment-preview-reset', handleReset)}
            </div>
          </div>

          {total > 1 ? (
            <footer
              className="flex shrink-0 items-center justify-center overflow-x-auto px-6 py-3"
              data-testid="attachment-preview-footer"
            >
              {/* The attachments as a strip of thumbnails: one tab stop, arrows move, Enter shows one. */}
              <Gallery
                label={t('attachment.title')}
                className="data-inline-attachment-preview-strip"
                cellSize={48}
                gap={8}
                columns={total}
                selected={String(safeIndex)}
                onPick={(key) => {
                  const next = Number(key)
                  if (next !== safeIndex) onIndexChange(next)
                }}
                items={items.map((item, idx) => {
                  const thumbSrc = resolveAttachment(host, item)
                  return {
                    key: String(idx),
                    label: t('attachment.showAttachment', { index: idx + 1 }),
                    preview: thumbSrc ? (
                      <img
                        src={thumbSrc}
                        alt={item.name || t('attachment.imageAltIndex', { index: idx + 1 })}
                        className="h-full w-full object-cover"
                        draggable={false}
                      />
                    ) : (
                      <span className="text-kui-2xs text-white/70">{idx + 1}</span>
                    ),
                    testId: 'attachment-preview-thumb',
                    data: { active: idx === safeIndex ? 'true' : 'false' },
                  }
                })}
              />
            </footer>
          ) : null}
        </div>
      </ModalContent>
    </Modal>
  )
}
