import { useMemo } from 'react';
import { assetUrl } from '../../utils/assetUrl';

interface RichDescriptionProps {
  html: string;
  className?: string;
}

/**
 * Renders sanitized HTML descriptions (Steam "About This Game", etc.) with
 * embedded images and GIFs. Image src attributes are rewritten through
 * Tauri's asset protocol so locally-cached files render offline; remote
 * http(s) URLs pass through untouched.
 *
 * The HTML has already been sanitized server-side (see `services/html_sanitize.rs`),
 * so dangerouslySetInnerHTML is safe here — we only need to do per-platform
 * URL fixups.
 */
export function RichDescription({ html, className = '' }: RichDescriptionProps) {
  const rewritten = useMemo(() => rewriteAssetSrcs(html), [html]);

  return (
    <div
      className={[
        // Tailwind-ish prose styling without the @tailwindcss/typography dep.
        'text-zinc-300 leading-relaxed text-sm',
        '[&_h1]:text-2xl [&_h1]:font-bold [&_h1]:text-white [&_h1]:mt-6 [&_h1]:mb-3',
        '[&_h2]:text-xl [&_h2]:font-semibold [&_h2]:text-white [&_h2]:mt-5 [&_h2]:mb-2',
        '[&_h3]:text-lg [&_h3]:font-semibold [&_h3]:text-zinc-100 [&_h3]:mt-4 [&_h3]:mb-2',
        '[&_p]:my-3',
        '[&_ul]:list-disc [&_ul]:pl-6 [&_ul]:my-3',
        '[&_ol]:list-decimal [&_ol]:pl-6 [&_ol]:my-3',
        '[&_li]:my-1',
        '[&_a]:text-violet-300 [&_a]:underline [&_a:hover]:text-violet-200',
        '[&_strong]:text-white',
        '[&_em]:text-zinc-200',
        '[&_img]:rounded-lg [&_img]:my-4 [&_img]:max-w-full [&_img]:h-auto [&_img]:block',
        '[&_blockquote]:border-l-2 [&_blockquote]:border-violet-500/40 [&_blockquote]:pl-4 [&_blockquote]:italic [&_blockquote]:text-zinc-400 [&_blockquote]:my-3',
        className,
      ].join(' ')}
      dangerouslySetInnerHTML={{ __html: rewritten }}
    />
  );
}

/**
 * Walk the HTML and replace each `src="<value>"` with a value that the
 * webview can load: file paths go through Tauri's asset protocol, remote
 * URLs pass through untouched. Operates on the raw string to avoid the
 * cost of parsing into a DOM just for this.
 */
function rewriteAssetSrcs(html: string): string {
  return html.replace(/(<img\b[^>]*?\bsrc=)("([^"]*)"|'([^']*)')/gi, (_full, prefix, _quoted, dq, sq) => {
    const original = (dq ?? sq ?? '').trim();
    if (!original) return `${prefix}""`;
    const resolved = assetUrl(original) ?? original;
    return `${prefix}"${escapeAttr(resolved)}"`;
  });
}

function escapeAttr(value: string): string {
  return value.replace(/&/g, '&amp;').replace(/"/g, '&quot;');
}
