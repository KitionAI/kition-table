import type { ComponentType, ReactNode } from 'react'
import { SearchIcon as Search } from '@kition/tessera/icons/react'

import { ModalDescription, ModalTitle, TextInput } from '@kition/sdk/editor'
import { ListBox, type IconComponent } from '@kition/tessera/ui'

export type TemplateCategoryItem<CategoryId extends string> = {
  id: CategoryId
  label: string
  icon: IconComponent
}

// Important: Tessera's modal stylesheet loads after the editor's Tailwind and sizes and pads every modal.
export const TEMPLATE_LIBRARY_DIALOG_CLASSNAME =
  '!h-[min(700px,calc(100vh-4rem))] !max-h-none !w-[calc(100vw-2rem)] max-w-none !gap-0 !overflow-hidden !p-0 md:!w-[min(1040px,calc(100vw-8rem))]'

/** The template library's frame: a title bar, a search box and categories at the side, and the gallery. */
export function TemplateLibraryFrame<CategoryId extends string>({
  title,
  description,
  icon: Icon,
  query,
  onQueryChange,
  searchPlaceholder,
  categoriesLabel,
  categories,
  activeCategory,
  onCategoryChange,
  children,
}: {
  title: string
  description: string
  icon: ComponentType<{ className?: string }>
  query: string
  onQueryChange: (value: string) => void
  searchPlaceholder: string
  categoriesLabel: string
  categories: Array<TemplateCategoryItem<CategoryId>>
  activeCategory: CategoryId
  onCategoryChange: (category: CategoryId) => void
  children: ReactNode
}) {
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <header className="flex h-14 shrink-0 items-center gap-4 border-b px-5">
        <span className="grid size-8 place-items-center rounded-lg bg-primary text-primary-foreground">
          <Icon className="size-4" />
        </span>
        <ModalTitle className="text-lg font-semibold text-foreground">{title}</ModalTitle>
        <ModalDescription className="sr-only">{description}</ModalDescription>
      </header>

      <div className="grid min-h-0 flex-1 grid-cols-[208px_minmax(0,1fr)] max-lg:grid-cols-[196px_minmax(0,1fr)] max-md:grid-cols-1">
        <aside className="flex min-h-0 flex-col border-r bg-sidebar px-3 py-4 text-sidebar-foreground max-md:hidden">
          <TextInput
            type="search"
            prefix={<Search size={16} />}
            value={query}
            onChange={(event) => onQueryChange(event.target.value)}
            placeholder={searchPlaceholder}
            aria-label={searchPlaceholder}
          />
          {/* The categories, one chosen (none while searching): Up and Down move, a press chooses. */}
          <ListBox
            className="mt-3 min-h-0 flex-1 overflow-y-auto"
            label={categoriesLabel}
            rows={categories.map((category) => ({
              key: category.id,
              label: category.label,
              icon: category.icon,
              testId: `workspace-template-category-${category.id}`,
            }))}
            selected={query ? [] : [activeCategory]}
            onSelect={(keys) => {
              if (keys[0]) onCategoryChange(keys[0] as CategoryId)
            }}
          />
        </aside>

        <main className="min-h-0 overflow-y-auto bg-background px-6 pb-8 pt-6">
          {children}
        </main>
      </div>
    </div>
  )
}
