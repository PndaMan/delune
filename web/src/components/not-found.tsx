import { Link } from "@tanstack/react-router"

import { EmptyState } from "@/components/empty-state"
import { Button } from "@/components/ui/button"

/** A page that isn't there, or isn't there for you: the same screen either way. */
export function NotFound() {
  return (
    <EmptyState
      illumination={0.15}
      title="Nothing here"
      className="py-24"
      action={
        <Button nativeButton={false} render={<Link to="/" search={{}} />}>
          Search
        </Button>
      }
    />
  )
}
