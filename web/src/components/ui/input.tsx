import * as React from "react"
import { Input as InputPrimitive } from "@base-ui/react/input"
import { cn } from "@/lib/utils"

function Input({ className, type, ...props }: React.ComponentProps<"input">) {
  return (
    <InputPrimitive
      type={type}
      data-slot="input"
      className={cn(
        "h-8 w-full min-w-0 rounded-lg border border-input bg-transparent px-3 py-1 type-row-title transition-colors outline-none file:inline-flex file:h-6 file:border-0 file:bg-transparent file:type-detail file:font-medium file:text-foreground placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 disabled:pointer-events-none disabled:cursor-not-allowed disabled:bg-input/20 disabled:opacity-50 aria-invalid:border-destructive aria-invalid:ring-3 aria-invalid:ring-destructive/20 md:type-detail dark:bg-input/10 dark:disabled:bg-input/30 dark:aria-invalid:border-destructive/50 dark:aria-invalid:ring-destructive/40",
        className
      )}
      {...props}
    />
  )
}

/**
 * A field that leads a page or sits beside a page's action buttons (round 11): the same 48 height
 * as `size="action"` buttons, so a field and its button line up (Soulseek, Messages, Rooms).
 */
const FIELD = "h-12 flex-1 rounded-xl px-4 type-body md:type-body"

export { FIELD, Input }
