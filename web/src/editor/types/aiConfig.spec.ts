import { describe, expect, it } from 'vitest'
import {
  isAttachmentAIConfig,
  isTextAIConfig,
  normalizeAIConfig,
  type AnyAIConfig,
} from './aiConfig'
import {
  attachmentAIConfigSchema,
  textAIConfigSchema,
} from './aiConfigSchemas'

describe('attachmentAIConfigSchema', () => {
  it('accepts a valid imageGeneration config', () => {
    const result = attachmentAIConfigSchema.safeParse({
      kind: 'imageGeneration',
      enabled: true,
      autoUpdate: false,
      sourceFieldId: 12,
      n: 2,
      quality: 'medium',
      aspectRatio: '1:1',
      resolution: '1K',
    })
    expect(result.success).toBe(true)
  })

  it('rejects imageGeneration missing sourceFieldId', () => {
    const result = attachmentAIConfigSchema.safeParse({
      kind: 'imageGeneration',
      enabled: true,
      autoUpdate: false,
    })
    expect(result.success).toBe(false)
  })

  it('rejects imageGeneration with negative sourceFieldId', () => {
    const result = attachmentAIConfigSchema.safeParse({
      kind: 'imageGeneration',
      enabled: true,
      autoUpdate: false,
      sourceFieldId: -1,
    })
    expect(result.success).toBe(false)
  })

  it('accepts a valid imageCustomization config', () => {
    const result = attachmentAIConfigSchema.safeParse({
      kind: 'imageCustomization',
      enabled: true,
      autoUpdate: false,
      prompt: 'Make it look like a watercolor',
    })
    expect(result.success).toBe(true)
  })

  it('limits image variants to five', () => {
    const valid = attachmentAIConfigSchema.safeParse({
      kind: 'imageCustomization',
      enabled: true,
      autoUpdate: false,
      prompt: 'Create five variants',
      n: 5,
    })
    const invalid = attachmentAIConfigSchema.safeParse({
      kind: 'imageCustomization',
      enabled: true,
      autoUpdate: false,
      prompt: 'Create six variants',
      n: 6,
    })
    expect(valid.success).toBe(true)
    expect(invalid.success).toBe(false)
  })

  it('rejects imageCustomization with empty prompt', () => {
    const result = attachmentAIConfigSchema.safeParse({
      kind: 'imageCustomization',
      enabled: true,
      autoUpdate: false,
      prompt: '',
    })
    expect(result.success).toBe(false)
  })
})

describe('normalizeAIConfig', () => {
  it('strips a legacy size from image customization configs', () => {
    const config = {
      kind: 'imageCustomization',
      enabled: true,
      autoUpdate: false,
      prompt: 'Create a thumbnail',
      size: '1792x1024',
    } as unknown as AnyAIConfig
    expect(normalizeAIConfig(config)).not.toHaveProperty('size')
  })

  it('strips a legacy size from image generation configs so aspect ratio wins', () => {
    const config = {
      kind: 'imageGeneration',
      enabled: true,
      autoUpdate: false,
      sourceFieldId: 1,
      size: '1024x1024',
      n: 1,
      quality: 'medium',
      aspectRatio: '1:1',
      resolution: '1K',
      imageUseCase: 'inlineIllustration',
    } as const

    expect(normalizeAIConfig(config)).not.toBe(config)
    expect(normalizeAIConfig(config)).not.toHaveProperty('size')
    expect(normalizeAIConfig(config)).toMatchObject({ aspectRatio: '1:1', resolution: '1K' })
  })

  it('accepts null and undefined configs', () => {
    expect(normalizeAIConfig(null)).toBeNull()
    expect(normalizeAIConfig(undefined)).toBeUndefined()
  })
})

describe('useCaseSchema / imageUseCase', () => {
  const baseGeneration = {
    kind: 'imageGeneration' as const,
    enabled: true,
    autoUpdate: false,
    sourceFieldId: 1,
  }

  const baseCustomization = {
    kind: 'imageCustomization' as const,
    enabled: true,
    autoUpdate: false,
    prompt: 'Make it pop',
  }

  it('defaults imageUseCase to inlineIllustration when omitted (imageGeneration)', () => {
    const result = attachmentAIConfigSchema.safeParse(baseGeneration)
    expect(result.success).toBe(true)
    if (result.success) {
      expect(result.data.imageUseCase).toBe('inlineIllustration')
    }
  })

  it('defaults imageUseCase to inlineIllustration when omitted (imageCustomization)', () => {
    const result = attachmentAIConfigSchema.safeParse(baseCustomization)
    expect(result.success).toBe(true)
    if (result.success) {
      expect(result.data.imageUseCase).toBe('inlineIllustration')
    }
  })

  it.each([
    'coverIllustration',
    'inlineIllustration',
    'infographicDiagram',
    'productShowcase',
    'iconBrand',
    'other',
  ] as const)('accepts imageUseCase value "%s"', (useCase) => {
    // useCaseSchema is shared by both imageGeneration and imageCustomization;
    // testing against imageGeneration is sufficient.
    const result = attachmentAIConfigSchema.safeParse({ ...baseGeneration, imageUseCase: useCase })
    expect(result.success).toBe(true)
    if (result.success) {
      expect(result.data.imageUseCase).toBe(useCase)
    }
  })

  it('rejects an invalid imageUseCase value', () => {
    const result = attachmentAIConfigSchema.safeParse({ ...baseGeneration, imageUseCase: 'banner' })
    expect(result.success).toBe(false)
  })
})

describe('textAIConfigSchema', () => {
  it('accepts textGeneration with prompt', () => {
    const result = textAIConfigSchema.safeParse({
      kind: 'textGeneration',
      enabled: true,
      autoUpdate: false,
      prompt: 'Write a summary of {{description}}',
    })
    expect(result.success).toBe(true)
  })

  it('accepts summarize with sourceFieldId', () => {
    expect(textAIConfigSchema.safeParse({
      kind: 'summarize',
      enabled: true,
      autoUpdate: false,
      sourceFieldId: 7,
    }).success).toBe(true)
  })

  it('accepts translate with targetLanguage', () => {
    expect(textAIConfigSchema.safeParse({
      kind: 'translate',
      enabled: true,
      autoUpdate: false,
      sourceFieldId: 7,
      targetLanguage: 'zh',
    }).success).toBe(true)
  })

  it('rejects classify with fewer than 2 categories', () => {
    expect(textAIConfigSchema.safeParse({
      kind: 'classify',
      enabled: true,
      autoUpdate: false,
      sourceFieldId: 7,
      categories: ['only one'],
    }).success).toBe(false)
  })

  it('accepts extract with sourceFieldId', () => {
    expect(textAIConfigSchema.safeParse({
      kind: 'extract',
      enabled: true,
      autoUpdate: false,
      sourceFieldId: 7,
    }).success).toBe(true)
  })

  it('accepts customize with prompt', () => {
    expect(textAIConfigSchema.safeParse({
      kind: 'customize',
      enabled: true,
      autoUpdate: false,
      prompt: 'Add an emoji to {{title}}',
    }).success).toBe(true)
  })
})

describe('type guards', () => {
  it('isAttachmentAIConfig returns true for imageGeneration and imageCustomization', () => {
    expect(isAttachmentAIConfig({
      kind: 'imageGeneration',
      enabled: true,
      autoUpdate: false,
      sourceFieldId: 1,
      n: 1,
      quality: 'medium',
      aspectRatio: '1:1',
      resolution: '1K',
      imageUseCase: 'inlineIllustration',
    })).toBe(true)
    expect(isAttachmentAIConfig({
      kind: 'imageCustomization',
      enabled: true,
      autoUpdate: false,
      prompt: 'x',
      n: 1,
      quality: 'medium',
      aspectRatio: '1:1',
      resolution: '1K',
      imageUseCase: 'inlineIllustration',
    })).toBe(true)
  })

  it('isAttachmentAIConfig returns false for text configs and undefined', () => {
    expect(isAttachmentAIConfig(undefined)).toBe(false)
    expect(isAttachmentAIConfig({
      kind: 'textGeneration',
      enabled: true,
      autoUpdate: false,
      prompt: 'x',
    })).toBe(false)
  })

  it('isTextAIConfig returns true for each text action type', () => {
    const actions = ['textGeneration', 'summarize', 'extract', 'translate', 'classify', 'customize'] as const
    for (const type of actions) {
      const config = {
        type,
        enabled: true,
        autoUpdate: false,
        prompt: 'x',
        sourceFieldId: 1,
        targetLanguage: 'en',
        categories: ['a', 'b'],
      } as any
      expect(isTextAIConfig(config)).toBe(true)
    }
  })

  it('isTextAIConfig returns false for attachment configs and undefined', () => {
    expect(isTextAIConfig(undefined)).toBe(false)
    expect(isTextAIConfig({
      kind: 'imageGeneration',
      enabled: true,
      autoUpdate: false,
      sourceFieldId: 1,
      n: 1,
      quality: 'medium',
      aspectRatio: '1:1',
      resolution: '1K',
      imageUseCase: 'inlineIllustration',
    })).toBe(false)
  })
})
