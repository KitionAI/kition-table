import type { Config } from 'tailwindcss'
import animate from 'tailwindcss-animate'

/**
 * A theme colour: the CSS variable `--name` (src/styles/theme.css), a whole colour from the host's
 * tokens rather than an HSL triple, mixed with `transparent` at Tailwind's opacity (`<alpha-value>`:
 * 1 without a modifier, 0.1 for `bg-primary/10`). Every utility family takes it, `@apply` too.
 */
const token = (name: string) => `color-mix(in srgb, var(--${name}) calc(<alpha-value> * 100%), transparent)`

/** The table editor's Tailwind theme, whose colours, radii, shadows, fonts and font sizes are the host's and Tessera's tokens (src/styles/theme.css). */
export default {
  darkMode: ['class'],
  // The editor, its UI primitives, and the kit's shell (relative to this file).
  content: {
    relative: true,
    files: ['./index.html', './src/**/*.{ts,tsx}'],
  },
  theme: {
    container: {
      center: true,
      padding: '2rem',
      screens: {
        '2xl': '1400px',
      },
    },
    extend: {
      screens: {
        narrow: { max: '1023px' },
        compact: { max: '767px' },
        tiny: { max: '479px' },
      },
      colors: {
        border: token('border'),
        input: token('input'),
        ring: token('ring'),
        background: token('background'),
        foreground: token('foreground'),
        'surface-soft': token('surface-soft'),
        'surface-strong': token('surface-strong'),
        'hairline-strong': token('hairline-strong'),
        'hairline-soft': token('hairline-soft'),
        brand: {
          DEFAULT: token('brand'),
          foreground: token('brand-foreground'),
        },
        'brand-active': token('brand-active'),
        primary: {
          DEFAULT: token('primary'),
          foreground: token('primary-foreground'),
        },
        secondary: {
          DEFAULT: token('secondary'),
          foreground: token('secondary-foreground'),
        },
        destructive: {
          DEFAULT: token('destructive'),
          foreground: token('destructive-foreground'),
          strong: token('destructive-strong'),
          border: token('destructive-border'),
          background: token('destructive-background'),
        },
        success: {
          DEFAULT: token('success'),
          foreground: token('success-foreground'),
          border: token('success-border'),
          background: token('success-background'),
        },
        warning: {
          DEFAULT: token('warning'),
          foreground: token('warning-foreground'),
          border: token('warning-border'),
          background: token('warning-background'),
        },
        muted: {
          DEFAULT: token('muted'),
          foreground: token('muted-foreground'),
        },
        subtle: {
          foreground: token('subtle-foreground'),
        },
        accent: {
          DEFAULT: token('accent'),
          foreground: token('accent-foreground'),
        },
        popover: {
          DEFAULT: token('popover'),
          foreground: token('popover-foreground'),
        },
        card: {
          DEFAULT: token('card'),
          foreground: token('card-foreground'),
        },
        tint: {
          peach: token('tint-peach'),
          rose: token('tint-rose'),
          mint: token('tint-mint'),
          lavender: token('tint-lavender'),
          sky: token('tint-sky'),
          yellow: token('tint-yellow'),
          'yellow-bold': token('tint-yellow-bold'),
          cream: token('tint-cream'),
          gray: token('tint-gray'),
        },
        sidebar: {
          DEFAULT: token('sidebar-background'),
          foreground: token('sidebar-foreground'),
          accent: token('sidebar-accent'),
          active: token('sidebar-active'),
        },
      },
      // Tessera's radii: controls (8 px), chips and small tiles (6), swatches (4), cards and panels (12).
      borderRadius: {
        lg: 'var(--radius)',
        md: 'var(--kui-radius-md)',
        sm: 'var(--kui-radius-sm)',
        xl: 'var(--kit-radius-card)',
      },
      fontFamily: {
        sans: ['var(--kit-font-sans)'],
        mono: ['var(--kit-font-mono)'],
      },
      // Tessera's type scale, at Tailwind's sizes: xs 12 px, sm 14, base 16, lg 18, xl 20.
      fontSize: {
        xs: ['var(--kui-font-size-sm)', { lineHeight: '1rem' }],
        sm: ['var(--kui-font-size-lg)', { lineHeight: '1.25rem' }],
        base: ['var(--kui-font-size-xl)', { lineHeight: '1.5rem' }],
        lg: ['var(--kui-font-size-2xl)', { lineHeight: '1.75rem' }],
        xl: ['var(--kui-font-size-3xl)', { lineHeight: '1.75rem' }],
        // Tessera's steps between Tailwind's (text-kui-md is 13 px, text-kui-xs 11, text-kui-2xs 10),
        // for the editor's own small text; the line height stays the element's.
        'kui-2xs': 'var(--kui-font-size-2xs)',
        'kui-xs': 'var(--kui-font-size-xs)',
        'kui-md': 'var(--kui-font-size-md)',
      },
      // Tessera has one shadow, the card's: popovers, menus, floating bars and raised cards take it.
      boxShadow: {
        soft: 'var(--shadow-soft)',
        floating: 'var(--shadow-floating)',
        toolbar: 'var(--shadow-toolbar)',
        elevated: 'var(--shadow-elevated)',
        md: 'var(--kit-shadow-card)',
        lg: 'var(--kit-shadow-card)',
        xl: 'var(--kit-shadow-card)',
      },
      transitionTimingFunction: {

        standard: 'cubic-bezier(0.2, 0, 0, 1)',
        emphasized: 'cubic-bezier(0.3, 0, 0, 1)',
        'spring-out': 'cubic-bezier(0.34, 1.56, 0.64, 1)',
      },
      transitionDuration: {

        fast: '120ms',
        base: '180ms',
        slow: '260ms',
      },
      keyframes: {
        'ai-bounce': {
          '0%, 80%, 100%': { transform: 'scale(0)' },
          '40%': { transform: 'scale(1)' },
        },
        popover: {
          '0%': { opacity: '0', transform: 'scale(0.98) translateY(-2px)' },
          '100%': { opacity: '1', transform: 'scale(1) translateY(0)' },
        },
        zoom: {
          '0%': { opacity: '0', transform: 'scale(0.96)' },
          '100%': { opacity: '1', transform: 'scale(1)' },
        },
        'fade-in-up': {
          '0%': { opacity: '0', transform: 'translateY(6px)' },
          '100%': { opacity: '1', transform: 'translateY(0)' },
        },
        'fade-in': {
          '0%': { opacity: '0' },
          '100%': { opacity: '1' },
        },
        shimmer: {
          '0%': { backgroundPosition: '-200% 0' },
          '100%': { backgroundPosition: '200% 0' },
        },
      },
      animation: {
        'ai-bounce': 'ai-bounce 1.4s infinite ease-in-out both',
        popover: 'popover 120ms ease-out',
        zoom: 'zoom 120ms ease-out',
        'fade-in-up': 'fade-in-up 260ms cubic-bezier(0.2, 0, 0, 1) both',
        'fade-in': 'fade-in 180ms cubic-bezier(0.2, 0, 0, 1) both',
        shimmer: 'shimmer 1.6s ease-in-out infinite',
      },
      spacing: {
        13: '3.25rem',
      },
      transitionProperty: {
        'bg-ease': 'background-color, border-color, color, fill, stroke',
      },
      zIndex: {
        1: '1',
        2: '2',
        500: '500',
      },
    },
  },
  plugins: [animate],
} satisfies Config
