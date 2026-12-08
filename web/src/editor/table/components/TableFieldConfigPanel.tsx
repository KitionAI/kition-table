import { useEffect, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'

import type { DataDateFormat, DataField, DataFieldType } from '../../types/dataDocument'
import { normalizeAIConfig, type AnyAIConfig } from '../../types/aiConfig'
import {
  getChoiceToneMap,
  getFieldTone,
  getSelectTone,
  normalizeChoiceList,
  normalizeChoiceTone,
  type ChoiceTone,
  type FieldSaveUpdates,
} from '../lib/tableEditorShared'

import { FieldNameSection } from './fieldConfig/FieldNameSection'
import { FieldTypeSection } from './fieldConfig/FieldTypeSection'
import { FieldValidationSection } from './fieldConfig/FieldValidationSection'
import { FieldChoicesSection } from './fieldConfig/FieldChoicesSection'
import { FieldFormulaSection } from './fieldConfig/FieldFormulaSection'
import { FieldAdvancedSection } from './fieldConfig/FieldAdvancedSection'
import { FieldAIConfigCard } from './fieldConfig/FieldAIConfigCard'
import { useTableHost } from '../ports/TableHost'
import { FieldShowAsSection, type LongTextShowAs } from './fieldConfig/FieldShowAsSection'
import { FieldDateFormatSection } from './fieldConfig/FieldDateFormatSection'
import { getTableDateFormat } from '../lib/dateFormatting'
import { Button, Modal, ModalContent, ModalDescription, ModalFooter, ModalHeader, ModalTitle, Sheet } from '@kition/sdk/editor'

interface Draft {
  title: string
  description: string
  kind: DataFieldType
  readonly: boolean
  choices: string[]
  choiceTones: Record<string, string>
  formula: string
  aiConfig: AnyAIConfig | undefined
  columnTone: string
  longTextShowAs: LongTextShowAs
  dateFormat: DataDateFormat
}

function draftFromField(field: DataField): Draft {
  const rawShowAs = field.options?.showAs
  const longTextShowAs: LongTextShowAs =
    rawShowAs === 'markdown' || rawShowAs === 'text' ? rawShowAs : 'text'
  return {
    title: field.title,
    description: typeof field.options?.description === 'string' ? field.options.description : '',
    kind: field.kind,
    readonly: field.readonly,
    choices: normalizeChoiceList(field),
    choiceTones: getChoiceToneMap(field),
    formula: field.formula || '',
    aiConfig: normalizeAIConfig(field.aiConfig) ?? undefined,
    columnTone: getFieldTone(field),
    longTextShowAs,
    dateFormat: getTableDateFormat(field),
  }
}

function serializeDraft(d: Draft): string {
  return JSON.stringify(d)
}

export function FieldConfigPanel({
  field,
  fields,
  busy,
  onClose,
  onSave,
}: {
  field: DataField
  fields: DataField[]
  busy: boolean
  onClose: () => void
  onSave: (updates: FieldSaveUpdates) => void | Promise<void>
}) {
  const { t } = useTranslation(['table', 'common'])
  const { ai } = useTableHost()
  const [draft, setDraft] = useState<Draft>(() => draftFromField(field))
  const [originalSnapshot, setOriginalSnapshot] = useState<string>(() =>
    serializeDraft(draftFromField(field)),
  )
  const [showAdvanced, setShowAdvanced] = useState(false)
  const [confirmOpen, setConfirmOpen] = useState(false)

  const dirty = useMemo(() => serializeDraft(draft) !== originalSnapshot, [draft, originalSnapshot])

  useEffect(() => {
    if (dirty) return
    const next = draftFromField(field)
    setDraft(next)
    setOriginalSnapshot(serializeDraft(next))
  }, [field, dirty])

  function patch(partial: Partial<Draft>) {
    setDraft((current) => ({ ...current, ...partial }))
  }

  const supportsAI = draft.kind === 'attachment' || draft.kind === 'text' || draft.kind === 'longText'
  const isSelectType = draft.kind === 'singleSelect' || draft.kind === 'multiSelect'
  const isFormulaType = draft.kind === 'formula'
  const isLongText = draft.kind === 'longText'
  const isDateType = draft.kind === 'date' || draft.kind === 'datetime'

  function handleTypeChange(next: DataFieldType) {
    const currentIsDateType = draft.kind === 'date' || draft.kind === 'datetime'
    patch({
      kind: next,
      ...(!currentIsDateType && (next === 'date' || next === 'datetime')
        ? { dateFormat: getTableDateFormat({ kind: next }) }
        : {}),
    })
  }

  function buildUpdates(): FieldSaveUpdates {
    const selectChoices = draft.choices.map((c) => c.trim()).filter(Boolean)
    const nextChoiceTones = selectChoices.reduce<Record<string, ChoiceTone>>((acc, choice) => {
      acc[choice] = { preset: normalizeChoiceTone(draft.choiceTones[choice] || '') || getSelectTone(choice) }
      return acc
    }, {})
    return {
      title: draft.title.trim() || field.title,
      kind: draft.kind,
      readonly: draft.readonly || isFormulaType,
      options: {
        ...(field.options || {}),
        columnTone: { preset: draft.columnTone },
        description: draft.description.trim() || undefined,
        ...(isSelectType ? { choices: selectChoices, choiceTones: nextChoiceTones } : {}),
        aiConfig: supportsAI ? (draft.aiConfig ?? null) : null,
        showAs: isLongText ? draft.longTextShowAs : undefined,
        dateFormat: isDateType ? draft.dateFormat : undefined,
      },
      formula: isFormulaType ? draft.formula.trim() : field.formula,
    }
  }

  async function handleSave() {
    await onSave(buildUpdates())
    setOriginalSnapshot(serializeDraft(draft))
    onClose()
  }

  function attemptCancel() {
    if (!dirty) {
      onClose()
      return
    }
    setConfirmOpen(true)
  }

  function discardChanges() {
    const fresh = draftFromField(field)
    setDraft(fresh)
    setOriginalSnapshot(serializeDraft(fresh))
    setConfirmOpen(false)
    onClose()
  }

  return (
    <>
      <Sheet
        open={true}
        testId="right-sheet"
        onClose={onClose}
        dirty={dirty}
        onRequestClose={attemptCancel}
        title={t('fieldConfigPanel.editField')}
        footer={
          <>
            <Button size="md" variant="ghost" onClick={attemptCancel} disabled={busy}>
              {t('common:actions.cancel')}
            </Button>
            <Button variant="primary" size="md" onClick={() => void handleSave()} disabled={busy || !dirty}>
              {t('common:actions.save')}
            </Button>
          </>
        }
      >
        <div className="flex flex-col gap-4">
          <FieldNameSection
            name={draft.title}
            description={draft.description}
            onNameChange={(next) => patch({ title: next })}
            onDescriptionChange={(next) => patch({ description: next })}
            onToggleAdvanced={() => setShowAdvanced((prev) => !prev)}
          />
          <FieldAdvancedSection
            open={showAdvanced}
            columnTone={draft.columnTone}
            fieldId={field.id}
            onColumnToneChange={(next) => patch({ columnTone: next })}
          />
          <FieldTypeSection
            type={draft.kind}
            onChange={handleTypeChange}
          />
          {isDateType ? (
            <FieldDateFormatSection
              value={draft.dateFormat}
              onChange={(next) => patch({ dateFormat: next })}
            />
          ) : null}
          <hr className="border-border" />
          <FieldValidationSection
            readonly={draft.readonly}
            readonlyLocked={isFormulaType}
            onReadonlyChange={(next) => patch({ readonly: next })}
          />
          {isSelectType ? (
            <>
              <hr className="border-border" />
              <FieldChoicesSection
                choices={draft.choices}
                choiceTones={draft.choiceTones}
                onChoicesChange={(next) => patch({ choices: next })}
                onChoiceTonesChange={(next) => patch({ choiceTones: next })}
              />
            </>
          ) : null}
          {isFormulaType ? (
            <>
              <hr className="border-border" />
              <FieldFormulaSection
                formula={draft.formula}
                currentFieldId={field.id}
                fields={fields}
                onChange={(next) => patch({ formula: next })}
              />
            </>
          ) : null}
          {supportsAI && ai ? (
            <>
              <hr className="border-border" />
              <FieldAIConfigCard
                field={{ ...field, kind: draft.kind }}
                fields={fields}
                value={draft.aiConfig}
                onChange={(next) => patch({ aiConfig: next })}
              />
            </>
          ) : null}
          {isLongText ? (
            <>
              <hr className="border-border" />
              <FieldShowAsSection
                value={draft.longTextShowAs}
                onChange={(next) => patch({ longTextShowAs: next })}
              />
            </>
          ) : null}
        </div>
      </Sheet>

      <Modal open={confirmOpen} onOpenChange={setConfirmOpen}>
        <ModalContent size="sm">
          <ModalHeader>
            <ModalTitle>{t('fieldConfigPanel.saveChangesTitle')}</ModalTitle>
            <ModalDescription>{t('fieldConfigPanel.unsavedChanges')}</ModalDescription>
          </ModalHeader>
          <ModalFooter>
            <Button size="md" variant="ghost" onClick={() => setConfirmOpen(false)}>
              {t('fieldConfigPanel.continueEditing')}
            </Button>
            <Button size="md" variant="danger" onClick={discardChanges}>
              {t('fieldConfigPanel.discard')}
            </Button>
            <Button variant="primary" size="md" onClick={() => void handleSave().then(() => setConfirmOpen(false))} disabled={busy}>
              {t('common:actions.save')}
            </Button>
          </ModalFooter>
        </ModalContent>
      </Modal>
    </>
  )
}
