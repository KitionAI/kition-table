import { ArrowLeftIcon as ArrowLeft, BriefcaseBusinessIcon as BriefcaseBusiness, DatabaseIcon as Database, EyeIcon as Eye, ListChecksIcon as ListChecks, LayoutDashboardIcon as LayoutDashboard, LoaderCircleIcon as LoaderCircle, PlusIcon as Plus, SparklesIcon as Sparkles, WorkflowIcon as Workflow } from '@kition/tessera/icons/react'
import { useEffect, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'

import {
  getBuiltinTableTemplates,
  type TableTemplateCategory,
  type TableTemplateDefinition,
  type TableTemplateRecordValue,
  type TableTemplateResource,
} from './tableTemplates'
import {
  isTemplateAssetReference,
  loadTemplateAssetManifest,
  templateAssetURL,
  type TableTemplateAssetManifestItem,
} from './templateAssets'
import { cn } from '../lib/cn'
import { TEMPLATE_LIBRARY_DIALOG_CLASSNAME, TemplateLibraryFrame } from './TemplateLibraryFrame'
import { Button, Modal, ModalContent, ModalDescription, ModalTitle } from '@kition/sdk/editor'
import { Gallery, ListBox, type GalleryItem } from '@kition/tessera/ui'

type TemplateLibraryDialogProps = {
  open: boolean
  busy?: boolean
  onOpenChange: (open: boolean) => void
  onSelect: (template?: TableTemplateDefinition) => Promise<boolean>
}

const TEMPLATE_CATEGORIES: Array<{
  id: TableTemplateCategory
  labelKey: string
  icon: typeof Sparkles
}> = [
  { id: 'recommended', labelKey: 'templateLibrary.category.recommended', icon: Sparkles },
  { id: 'ai-workflows', labelKey: 'templateLibrary.category.aiWorkflows', icon: Workflow },
  { id: 'business', labelKey: 'templateLibrary.category.business', icon: BriefcaseBusiness },
  { id: 'projects', labelKey: 'templateLibrary.category.projects', icon: ListChecks },
]

export function TemplateLibraryDialog({
  open,
  busy = false,
  onOpenChange,
  onSelect,
}: TemplateLibraryDialogProps) {
  const { t } = useTranslation('table')
  const templates = useMemo(() => getBuiltinTableTemplates(t), [t])
  const [pendingId, setPendingId] = useState<string | null>(null)
  const [errorMessage, setErrorMessage] = useState('')
  const [selectedTemplate, setSelectedTemplate] = useState<TableTemplateDefinition | null>(null)
  const [activeResourceId, setActiveResourceId] = useState('')
  const [activeCategory, setActiveCategory] = useState<TableTemplateCategory>('recommended')
  const [query, setQuery] = useState('')
  const disabled = busy || pendingId !== null
  const categories = useMemo(() => TEMPLATE_CATEGORIES.map((category) => ({ ...category, label: t(category.labelKey) })), [t])
  const filteredTemplates = useMemo(() => {
    const normalizedQuery = query.trim().toLowerCase()
    return templates.filter((template) => {
      const categoryMatches = normalizedQuery
        ? true
        : (template.categories || ['recommended']).includes(activeCategory)
      const queryMatches = !normalizedQuery
        || `${template.title} ${template.description}`.toLowerCase().includes(normalizedQuery)
      return categoryMatches && queryMatches
    })
  }, [activeCategory, query, templates])

  const heading = (query ? t('templateLibrary.searchResults', { query }) : categories.find((item) => item.id === activeCategory)?.label) ?? ''

  const openTemplate = (template: TableTemplateDefinition) => {
    setSelectedTemplate(template)
    setActiveResourceId(template.snapshot.defaultResourceId)
    setErrorMessage('')
  }

  const closeTemplate = () => {
    if (disabled) return
    setSelectedTemplate(null)
    setActiveResourceId('')
    setErrorMessage('')
  }

  const createTemplate = async (template?: TableTemplateDefinition) => {
    setPendingId(template?.id || 'blank')
    setErrorMessage('')
    try {
      if (!await onSelect(template)) {
        setErrorMessage(t('templateLibrary.createFailed'))
      }
    } finally {
      setPendingId(null)
    }
  }

  return (
    <Modal open={open} onOpenChange={(nextOpen) => (disabled ? null : onOpenChange(nextOpen))}>
      <ModalContent
        size="none"
        className={TEMPLATE_LIBRARY_DIALOG_CLASSNAME}
        data-testid="table-template-library-dialog"
        disableAutoFocus
      >
        {selectedTemplate ? (
          <TemplateDetail
            template={selectedTemplate}
            activeResourceId={activeResourceId}
            disabled={disabled}
            errorMessage={errorMessage}
            onActiveResourceChange={setActiveResourceId}
            onBack={closeTemplate}
            onUse={() => void createTemplate(selectedTemplate)}
          />
        ) : (
          <TemplateLibraryFrame
            title={t('templateLibrary.center')}
            description={t('templateLibrary.centerDescription')}
            icon={Sparkles}
            query={query}
            onQueryChange={setQuery}
            searchPlaceholder={t('templateLibrary.searchPlaceholder')}
            categoriesLabel={t('templateLibrary.categories')}
            categories={categories}
            activeCategory={activeCategory}
            onCategoryChange={(category) => {
              setActiveCategory(category)
              setQuery('')
            }}
          >
            <section className="mx-auto max-w-7xl">
              <div className="mb-6 flex items-center justify-between gap-4">
                <div>
                  <h3 className="text-xl font-semibold text-foreground">{heading}</h3>
                  <p className="mt-1 text-sm text-muted-foreground">{t('templateLibrary.categoryHint')}</p>
                </div>
                {errorMessage ? <span className="text-xs text-destructive" role="alert">{errorMessage}</span> : null}
              </div>
              {/* The catalog, a Tessera Gallery of cards (one tab stop, the arrows move between
                  cards): a click, Enter or Space on a card previews the template (the blank card
                  makes a blank table); Preview and Use show over its cover on hover or focus. */}
              <Gallery
                label={heading}
                cell="card"
                fill
                cellSize={{ width: 220, height: 'auto' }}
                gap="32px 24px"
                disabled={disabled}
                testId="table-template-gallery"
                items={[
                  ...(!query && activeCategory === 'recommended' ? [blankTemplateItem(t, pendingId === 'blank')] : []),
                  ...filteredTemplates.map((template) => templateItem(t, template, {
                    disabled,
                    busy: pendingId === template.id,
                    onPreview: () => openTemplate(template),
                    onUse: () => void createTemplate(template),
                  })),
                ]}
                onPick={(key) => {
                  if (key === BLANK_KEY) {
                    void createTemplate()
                    return
                  }
                  const template = filteredTemplates.find((candidate) => candidate.id === key)
                  if (template) openTemplate(template)
                }}
              />
              {!filteredTemplates.length ? (
                <div className="mt-16 text-center text-sm text-muted-foreground">{t('templateLibrary.noMatches')}</div>
              ) : null}
            </section>
          </TemplateLibraryFrame>
        )}
      </ModalContent>
    </Modal>
  )
}

/** The blank card's key in the catalog's Gallery (no template has it). */
const BLANK_KEY = '__blank'

type Translate = ReturnType<typeof useTranslation<'table'>>['t']

/** The catalog's first card: a new blank table (test ids table-template-blank-card, table-template-blank on its cover). */
function blankTemplateItem(t: Translate, busy: boolean): GalleryItem {
  return {
    key: BLANK_KEY,
    label: t('templateLibrary.newWorkspace'),
    title: null,
    testId: 'table-template-blank-card',
    preview: (
      <span className="relative block aspect-[16/9] w-full bg-muted/25" data-testid="table-template-blank">
        <span className="absolute inset-0 grid place-items-center">
          <span className="text-center">
            <span className="relative mx-auto block size-20">
              <span className="absolute inset-2 -rotate-6 rounded-xl border border-dashed border-primary/25 bg-background" />
              <span className="absolute inset-3 rotate-6 rounded-xl border border-border bg-background shadow-sm" />
              <span className="absolute inset-0 grid place-items-center"><Plus className="size-7 text-primary" /></span>
            </span>
            <span className="mt-2 block text-xs font-medium text-muted-foreground">{t('templateLibrary.blankWorkspace')}</span>
          </span>
        </span>
        {busy ? <span className="absolute inset-0 grid place-items-center bg-background/70"><LoaderCircle className="size-6 animate-spin text-primary" /></span> : null}
      </span>
    ),
    body: <TemplateCardText title={t('templateLibrary.newWorkspace')} description={t('templateLibrary.blankHint')} />,
  }
}

/** A template's card: its cover (test id table-template-<id>), Preview and Use over it, its title and description under it. */
function templateItem(
  t: Translate,
  template: TableTemplateDefinition,
  { disabled, busy, onPreview, onUse }: { disabled: boolean; busy: boolean; onPreview: () => void; onUse: () => void },
): GalleryItem {
  return {
    key: template.id,
    label: template.title,
    title: null,
    testId: `table-template-card-${template.id}`,
    preview: <TemplatePreviewCard template={template} busy={busy} />,
    actions: (
      <>
        <Button size="sm" variant="secondary" disabled={disabled} onClick={onPreview}>
          {t('templateLibrary.preview')}
        </Button>
        <Button size="sm" variant="primary" disabled={disabled} onClick={onUse}>
          {t('templateLibrary.use')}
        </Button>
      </>
    ),
    body: <TemplateCardText title={template.title} description={template.description} />,
  }
}

function TemplateCardText({ title, description }: { title: string; description: string }) {
  return (
    <>
      <h4 className="mt-2 min-w-0 truncate text-sm font-semibold text-foreground">{title}</h4>
      <p className="line-clamp-2 min-h-8 text-xs leading-4 text-muted-foreground">{description}</p>
    </>
  )
}

function TemplateDetail({
  template,
  activeResourceId,
  disabled,
  errorMessage,
  onActiveResourceChange,
  onBack,
  onUse,
}: {
  template: TableTemplateDefinition
  activeResourceId: string
  disabled: boolean
  errorMessage: string
  onActiveResourceChange: (resourceId: string) => void
  onBack: () => void
  onUse: () => void
}) {
  const { t } = useTranslation('table')
  const activeResource = template.snapshot.resources.find((resource) => resource.id === activeResourceId)
    || template.snapshot.resources[0]

  return (
    <div className="flex min-h-0 flex-1 flex-col" data-testid="table-template-detail">
      <div className="flex items-start gap-4 border-b px-6 py-4">
        <Button
          type="button"
          variant="secondary"
          size="sm"
          disabled={disabled}
          onClick={onBack}
          data-testid="table-template-back"
        >
          <ArrowLeft className="size-4" />
          {t('templateLibrary.allTemplates')}
        </Button>
        <div className="min-w-0 flex-1">
          <ModalTitle className="truncate text-xl">{template.title}</ModalTitle>
          <ModalDescription className="mt-1 line-clamp-2">{template.description}</ModalDescription>
          <div className="mt-2 flex flex-wrap items-center gap-3 text-xs text-muted-foreground">
            <span className="inline-flex items-center gap-1"><Eye className="size-3.5" />{t('templateLibrary.readOnlyPreview')}</span>
            <span>{t('templateLibrary.resourceCount', { count: template.snapshot.resources.length })}</span>
            <span>{template.snapshot.includeData ? t('templateLibrary.sampleData') : t('templateLibrary.structureOnly')}</span>
          </div>
        </div>
        <div className="flex shrink-0 items-center gap-3">
          {errorMessage ? <span className="max-w-48 text-xs text-destructive" role="alert">{errorMessage}</span> : null}
          <Button
            variant="primary"
            size="md"
            type="button"
            disabled={disabled}
            onClick={onUse}
            data-testid="table-template-use"
          >
            {disabled ? <LoaderCircle className="size-4 animate-spin" /> : <Sparkles className="size-4" />}
            {t('templateLibrary.useTemplate')}
          </Button>
        </div>
      </div>

      <div className="grid min-h-0 flex-1 grid-cols-[240px_minmax(0,1fr)] bg-muted/30 max-md:grid-cols-1">
        <aside className="min-h-0 overflow-y-auto border-r bg-background p-3 max-md:border-b max-md:border-r-0">
          <div className="mb-2 px-2 text-kui-xs font-semibold uppercase tracking-wide text-muted-foreground">
            {t('templateLibrary.includedResources')}
          </div>
          {/* The template's tables and dashboards, one previewed: Up and Down move, a press shows one. */}
          <ListBox
            label={t('templateLibrary.includedResources')}
            rows={template.snapshot.resources.map((resource) => ({
              key: resource.id,
              text: resource.title,
              icon: resource.kind === 'dashboard' ? LayoutDashboard : Database,
              label: (
                <span className="block min-w-0 py-1">
                  <span className="block truncate text-sm font-medium">{resource.title}</span>
                  <span className="mt-0.5 block line-clamp-2 whitespace-normal text-kui-xs leading-4 text-muted-foreground">
                    {resource.description}
                  </span>
                </span>
              ),
              testId: `table-template-resource-${resource.id}`,
            }))}
            selected={activeResource ? [activeResource.id] : []}
            onSelect={(keys) => {
              if (keys[0]) onActiveResourceChange(keys[0])
            }}
          />
        </aside>

        <main className="min-h-0 overflow-auto p-5">
          <div className="mx-auto min-h-full max-w-5xl overflow-hidden rounded-xl border border-border bg-background shadow-soft">
            <TemplateResourcePreview template={template} resource={activeResource} />
          </div>
        </main>
      </div>
    </div>
  )
}

function TemplateResourcePreview({
  template,
  resource,
}: {
  template: TableTemplateDefinition
  resource?: TableTemplateResource
}) {
  const { t } = useTranslation('table')
  const [assetById, setAssetById] = useState<Map<string, TableTemplateAssetManifestItem>>(() => new Map())
  const [assetManifestStatus, setAssetManifestStatus] = useState<'idle' | 'loading' | 'ready' | 'error'>('idle')

  useEffect(() => {
    const manifestPath = template.assetManifestPath
    if (!manifestPath) {
      setAssetById(new Map())
      setAssetManifestStatus('idle')
      return
    }

    let cancelled = false
    setAssetById(new Map())
    setAssetManifestStatus('loading')
    void loadTemplateAssetManifest(manifestPath)
      .then((manifest) => {
        if (cancelled) return
        setAssetById(new Map(manifest.assets.map((asset) => [asset.id, asset])))
        setAssetManifestStatus('ready')
      })
      .catch(() => {
        if (cancelled) return
        setAssetManifestStatus('error')
      })

    return () => {
      cancelled = true
    }
  }, [template.assetManifestPath])

  if (!resource) return null

  if (resource.kind === 'table') {
    const table = template.tables.find((candidate) => candidate.title === resource.tableTitle) || template.tables[0]
    if (!table) return null
    return (
      <div className="min-h-[520px] bg-background">
        <div className="flex items-center justify-between border-b bg-surface-soft px-4 py-3">
          <div>
            <h3 className="text-sm font-semibold text-foreground">{resource.title}</h3>
            <p className="text-xs text-muted-foreground">{resource.description}</p>
          </div>
          <span className="rounded-md border bg-background px-2 py-1 text-xs text-muted-foreground">{t('templateLibrary.readOnly')}</span>
        </div>
        <div className="overflow-x-auto">
          <table className="w-full min-w-[760px] border-collapse text-left text-xs">
            <thead className="bg-muted/50 text-muted-foreground">
              <tr>{table.fields.slice(0, 7).map((field) => <th key={field.title} className="border-b border-r px-3 py-2 font-medium last:border-r-0">{field.title}</th>)}</tr>
            </thead>
            <tbody>
              {table.records.slice(0, 10).map((record, rowIndex) => (
                <tr key={rowIndex} className="text-foreground">
                  {table.fields.slice(0, 7).map((field) => {
                    const value = record[field.title]
                    const isAsset = isTemplateAssetReference(value)
                    return (
                      <td
                        key={field.title}
                        className={cn(
                          'border-b border-r px-3 py-2.5 last:border-r-0',
                          isAsset ? 'min-w-36' : 'max-w-56 truncate',
                        )}
                      >
                        {renderPreviewValue(value, field.title, assetById, assetManifestStatus, t)}
                      </td>
                    )
                  })}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
    )
  }

  if (resource.kind === 'dashboard') {
    const dashboard = template.dashboards?.find((candidate) => candidate.id === resource.id)
    return (
      <div className="min-h-[520px] bg-muted/30 p-5">
        <div className="mb-4 flex items-center gap-3 rounded-xl border bg-background px-4 py-3 shadow-sm">
          <span className="grid size-9 place-items-center rounded-lg bg-primary/10 text-primary">
            <LayoutDashboard className="size-4" />
          </span>
          <div>
            <h3 className="text-sm font-semibold text-foreground">{dashboard?.title || resource.title}</h3>
            <p className="text-xs text-muted-foreground">{t('templateLibrary.liveReporting')}</p>
          </div>
        </div>
        <div className="grid grid-cols-4 gap-3">
          {[['20', t('templateLibrary.stats.total')], ['7', t('templateLibrary.stats.completed')], ['8', t('templateLibrary.stats.important')], ['4', t('templateLibrary.stats.notStarted')]].map(([value, label]) => (
            <div key={label} className="rounded-xl border bg-background p-4 shadow-sm">
              <div className="text-2xl font-semibold text-primary">{value}</div>
              <div className="mt-1 text-xs text-muted-foreground">{label}</div>
            </div>
          ))}
        </div>
        <div className="mt-3 grid grid-cols-[0.8fr_1.2fr] gap-3">
          <div className="rounded-xl border bg-background p-4 shadow-sm">
            <div className="text-xs font-medium text-foreground">{t('templateLibrary.progressDistribution')}</div>
            <div className="mt-5 flex items-center justify-center">
              <div
                className="grid size-32 place-items-center rounded-full"
                style={{ background: 'conic-gradient(#5645d4 0 35%, #2a9d99 35% 80%, #dd5b00 80% 100%)' }}
              >
                <div className="size-20 rounded-full bg-background" />
              </div>
            </div>
          </div>
          <div className="rounded-xl border bg-background p-4 shadow-sm">
            <div className="text-xs font-medium text-foreground">{t('templateLibrary.tasksByAssignee')}</div>
            <div className="mt-5 flex h-32 items-end gap-2">
              {[38, 72, 48, 88, 55, 34, 62].map((height, index) => (
                <div
                  key={`${height}-${index}`}
                  className="flex-1 rounded-t bg-primary/70"
                  style={{ height: `${height}%` }}
                />
              ))}
            </div>
          </div>
        </div>
      </div>
    )
  }

  return null
}

function renderPreviewValue(
  value: TableTemplateRecordValue | undefined,
  fieldTitle: string,
  assetById: Map<string, TableTemplateAssetManifestItem>,
  assetManifestStatus: 'idle' | 'loading' | 'ready' | 'error',
  t: (key: string, values?: Record<string, unknown>) => string,
) {
  if (isTemplateAssetReference(value)) {
    const assets = value.assetIds
      .map((assetId) => assetById.get(assetId))
      .filter((asset): asset is TableTemplateAssetManifestItem => Boolean(asset))
    if (assets.length) {
      return (
        <span className="flex items-center gap-1.5">
          {assets.slice(0, 2).map((asset, index) => (
            asset.mimeType.startsWith('image/') ? (
              <img
                key={asset.id}
                alt={t('templateLibrary.assetAlt', { field: fieldTitle, index: index + 1 })}
                className="h-12 w-16 shrink-0 rounded-md border bg-muted object-cover"
                loading="lazy"
                src={templateAssetURL(asset.path)}
                data-testid={`table-template-preview-asset-${asset.id}`}
              />
            ) : (
              <span key={asset.id} className="max-w-32 truncate text-xs text-muted-foreground">
                {asset.sourceName}
              </span>
            )
          ))}
          {assets.length > 2 ? <span className="text-kui-xs text-muted-foreground">+{assets.length - 2}</span> : null}
        </span>
      )
    }
    if (assetManifestStatus === 'loading') {
      return <LoaderCircle className="size-4 animate-spin text-muted-foreground" aria-label={t('templateLibrary.previewLoading')} />
    }
    return <span className="text-xs text-muted-foreground">{t('templateLibrary.previewUnavailable')}</span>
  }
  if (Array.isArray(value)) return value.join(', ')
  if (typeof value === 'boolean') return value ? t('values.yes') : t('values.no')
  return value == null ? '' : String(value)
}

function TemplatePreviewCard({
  template,
  busy,
}: {
  template: TableTemplateDefinition
  busy: boolean
}) {
  return (
    <span className="relative block aspect-[16/9] w-full bg-muted/40" data-testid={`table-template-${template.id}`}>
      <img
        alt=""
        className="size-full object-cover"
        src={templateAssetURL(template.coverImage)}
      />
      {busy ? (
        <span className="absolute inset-0 grid place-items-center bg-background/70 backdrop-blur-[1px]">
          <LoaderCircle className="size-6 animate-spin text-primary" />
        </span>
      ) : null}
    </span>
  )
}
