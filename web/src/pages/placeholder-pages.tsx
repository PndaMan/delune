import { BackLink } from "@/components/back-link"
import { cn } from "@/lib/utils"

export function PageFrame({
  title,
  children,
  wide = false,
  action,
  back,
}: {
  title: string
  children: React.ReactNode
  wide?: boolean
  /** Shown beside the title, like an "add" button. */
  action?: React.ReactNode
  /** A pushed page: its back button, and where it goes when opened from a link. */
  back?: { to: string; label: string }
}) {
  return (
    <div
      className={cn(
        "mx-auto w-full px-page pb-12 sm:px-10",
        wide ? "max-w-[1100px]" : "max-w-[900px]",
      )}
    >
      {back && <BackLink parent={back} className="mt-2 sm:mt-6" />}
      <div className={cn("flex items-end justify-between gap-4 pb-2", back ? "pt-2" : "pt-10 sm:pt-14")}>
        <h1 className="type-display">{title}</h1>
        {action && <div className="shrink-0 pb-2">{action}</div>}
      </div>
      {children}
    </div>
  )
}
