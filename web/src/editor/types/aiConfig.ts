import type { AttachmentAIConfig, TextAIConfig } from './aiConfigSchemas'

export type { AttachmentAIConfig, DataFieldAIImageUseCase, TextAIConfig } from './aiConfigSchemas'

export type AnyAIConfig = AttachmentAIConfig | TextAIConfig

export function isAttachmentAIConfig(config: AnyAIConfig | undefined): config is AttachmentAIConfig {
  return !!config && (config.kind === 'imageGeneration' || config.kind === 'imageCustomization')
}

export function isTextAIConfig(config: AnyAIConfig | undefined): config is TextAIConfig {
  if (!config) return false
  switch (config.kind) {
    case 'textGeneration':
    case 'summarize':
    case 'extract':
    case 'translate':
    case 'classify':
    case 'customize':
      return true
    default:
      return false
  }
}
