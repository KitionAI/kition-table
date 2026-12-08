import { describe, expect, it } from 'vitest'
import type { DataField } from '../../types/dataDocument'
import { getOperatorLabel, getOperatorsForField, isFieldFilterable } from './operators'

function field(type: DataField['kind']): DataField {
  return {
    id: 1, userId: 1, documentId: 1, tableId: 1,
    name: 'f', title: 'F', kind: type,
    required: false, unique: false, readonly: false, isPrimary: false,
    order: 0,
    options: null, aiConfig: null,
    createdAt: '', updatedAt: '',
  }
}

describe('getOperatorsForField', () => {
  it('text fields offer text operators in display order', () => {
    expect(getOperatorsForField(field('text'))).toEqual([
      'is', 'isNot', 'contains', 'doesNotContain', 'isEmpty', 'isNotEmpty',
    ])
  })

  it('longText and url share text operators', () => {
    expect(getOperatorsForField(field('longText'))).toEqual(getOperatorsForField(field('text')))
    expect(getOperatorsForField(field('url'))).toEqual(getOperatorsForField(field('text')))
  })

  it('number / rating / autoNumber share number operators', () => {
    const expected = ['is', 'isNot', 'isGreater', 'isGreaterEqual', 'isLess', 'isLessEqual', 'isEmpty', 'isNotEmpty']
    expect(getOperatorsForField(field('number'))).toEqual(expected)
    expect(getOperatorsForField(field('rating'))).toEqual(expected)
    expect(getOperatorsForField(field('autoNumber'))).toEqual(expected)
  })

  it('date / datetime / createdTime / lastModifiedTime share date operators', () => {
    const expected = ['is', 'isNot', 'isWithIn', 'isBefore', 'isAfter', 'isOnOrBefore', 'isOnOrAfter', 'isEmpty', 'isNotEmpty']
    expect(getOperatorsForField(field('date'))).toEqual(expected)
    expect(getOperatorsForField(field('datetime'))).toEqual(expected)
    expect(getOperatorsForField(field('createdTime'))).toEqual(expected)
    expect(getOperatorsForField(field('lastModifiedTime'))).toEqual(expected)
  })

  it('singleSelect offers is/isNot/isAnyOf/isNoneOf/isEmpty/isNotEmpty', () => {
    expect(getOperatorsForField(field('singleSelect'))).toEqual([
      'is', 'isNot', 'isAnyOf', 'isNoneOf', 'isEmpty', 'isNotEmpty',
    ])
  })

  it('multiSelect offers hasAnyOf/hasAllOf/isExactly/isNotExactly/hasNoneOf/isEmpty/isNotEmpty', () => {
    expect(getOperatorsForField(field('multiSelect'))).toEqual([
      'hasAnyOf', 'hasAllOf', 'isExactly', 'isNotExactly', 'hasNoneOf', 'isEmpty', 'isNotEmpty',
    ])
  })

  it('checkbox offers only is', () => {
    expect(getOperatorsForField(field('checkbox'))).toEqual(['is'])
  })

  it('user / createdBy / lastModifiedBy share user operators', () => {
    const expected = ['is', 'isNot', 'isAnyOf', 'isNoneOf', 'isEmpty', 'isNotEmpty']
    expect(getOperatorsForField(field('user'))).toEqual(expected)
    expect(getOperatorsForField(field('createdBy'))).toEqual(expected)
    expect(getOperatorsForField(field('lastModifiedBy'))).toEqual(expected)
  })

  it('attachment offers only isEmpty/isNotEmpty', () => {
    expect(getOperatorsForField(field('attachment'))).toEqual(['isEmpty', 'isNotEmpty'])
  })

  it('hidden field types return empty operator list', () => {
    for (const t of ['documentLink', 'linkToRecord', 'lookup', 'rollup', 'formula', 'button'] as const) {
      expect(getOperatorsForField(field(t))).toEqual([])
    }
  })
})

describe('isFieldFilterable', () => {
  it('is true for filterable types', () => {
    expect(isFieldFilterable(field('text'))).toBe(true)
    expect(isFieldFilterable(field('multiSelect'))).toBe(true)
  })

  it('is false for hidden types', () => {
    expect(isFieldFilterable(field('documentLink'))).toBe(false)
    expect(isFieldFilterable(field('formula'))).toBe(false)
  })
})

describe('getOperatorLabel', () => {
  it('returns the human label for every operator', () => {
    expect(getOperatorLabel('is')).toBe('is')
    expect(getOperatorLabel('isNot')).toBe('is not')
    expect(getOperatorLabel('contains')).toBe('contains')
    expect(getOperatorLabel('doesNotContain')).toBe('does not contain')
    expect(getOperatorLabel('isEmpty')).toBe('is empty')
    expect(getOperatorLabel('isNotEmpty')).toBe('is not empty')
    expect(getOperatorLabel('isGreater')).toBe('>')
    expect(getOperatorLabel('isGreaterEqual')).toBe('≥')
    expect(getOperatorLabel('isLess')).toBe('<')
    expect(getOperatorLabel('isLessEqual')).toBe('≤')
    expect(getOperatorLabel('isAnyOf')).toBe('is any of')
    expect(getOperatorLabel('isNoneOf')).toBe('is none of')
    expect(getOperatorLabel('hasAnyOf')).toBe('has any of')
    expect(getOperatorLabel('hasAllOf')).toBe('has all of')
    expect(getOperatorLabel('isExactly')).toBe('is exactly')
    expect(getOperatorLabel('isNotExactly')).toBe('is not exactly')
    expect(getOperatorLabel('hasNoneOf')).toBe('has none of')
    expect(getOperatorLabel('isWithIn')).toBe('is within')
    expect(getOperatorLabel('isBefore')).toBe('is before')
    expect(getOperatorLabel('isAfter')).toBe('is after')
    expect(getOperatorLabel('isOnOrBefore')).toBe('is on or before')
    expect(getOperatorLabel('isOnOrAfter')).toBe('is on or after')
  })
})
