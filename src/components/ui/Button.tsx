import { ButtonHTMLAttributes, forwardRef } from 'react';

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: 'primary' | 'secondary' | 'ghost' | 'danger';
  size?: 'sm' | 'md' | 'lg';
}

const variants = {
  primary: 'bg-violet-600 hover:bg-violet-500 text-white border-violet-500',
  secondary: 'bg-zinc-700 hover:bg-zinc-600 text-zinc-100 border-zinc-600',
  ghost: 'bg-transparent hover:bg-zinc-700/50 text-zinc-300 border-transparent',
  danger: 'bg-red-700 hover:bg-red-600 text-white border-red-600',
};

const sizes = {
  sm: 'px-3 py-1.5 text-xs',
  md: 'px-4 py-2 text-sm',
  lg: 'px-6 py-3 text-base',
};

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(
  ({ variant = 'primary', size = 'md', className = '', children, ...props }, ref) => (
    <button
      ref={ref}
      className={`
        inline-flex items-center gap-2 rounded-lg border font-medium
        transition-all duration-150 focus:outline-none focus:ring-2 focus:ring-violet-500/70
        disabled:opacity-50 disabled:cursor-not-allowed
        ${variants[variant]} ${sizes[size]} ${className}
      `}
      {...props}
    >
      {children}
    </button>
  )
);

Button.displayName = 'Button';
