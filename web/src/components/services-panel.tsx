import { useState } from "react"
import { CircleAlert, CircleCheck, CircleDashed, LoaderCircle } from "lucide-react"

import { Button } from "@/components/ui/button"
import { errorText } from "@/lib/api"
import { formatAgo } from "@/lib/format"
import { serviceLine, useServices, useTestService, type ServiceState, type ServiceStatus } from "@/lib/services"
import { cn } from "@/lib/utils"

const GLYPH: Record<ServiceState, { icon: typeof CircleCheck; tone: string; label: string }> = {
  connected: { icon: CircleCheck, tone: "text-q-lossless", label: "Connected" },
  failing: {
    icon: CircleAlert,
    tone: "text-destructive",
    label: "Not working",
  },
  "not-set-up": {
    icon: CircleDashed,
    tone: "text-muted-foreground",
    label: "Not set up",
  },
}

/** Every outside service delune uses, one flat row each, with a live Test. */
export function ServicesPanel() {
  const services = useServices()
  const test = useTestService()
  // What each Test found, shown in place of the reason until the page is left.
  const [tested, setTested] = useState<Record<string, ServiceStatus>>({})
  const [testing, setTesting] = useState<string | null>(null)

  if (services.isPending) {
    return (
      <p className="flex items-center gap-2 px-5 py-8 text-muted-foreground">
        <LoaderCircle className="size-4 animate-spin" />
      </p>
    )
  }
  if (services.isError) {
    return (
      <div className="flex items-center gap-3 px-5 py-6">
        <p className="min-w-0 flex-1 text-destructive">{errorText(services.error)}</p>
        <Button variant="outline" onClick={() => void services.refetch()}>
          Try again
        </Button>
      </div>
    )
  }

  const run = (id: string) => {
    setTesting(id)
    test.mutate(id, {
      onSuccess: (result) => setTested((all) => ({ ...all, [id]: result })),
      onError: (error) =>
        setTested((all) => ({
          ...all,
          [id]: {
            ...services.data.find((s) => s.id === id)!,
            state: "failing",
            reason: errorText(error),
          },
        })),
      onSettled: () => setTesting(null),
    })
  }

  return (
    <ul className="divide-y">
      {services.data.map((service) => {
        const result = tested[service.id]
        const state = result?.state ?? service.state
        const { icon: Icon, tone, label } = GLYPH[state]
        const line = serviceLine(service, result, formatAgo)
        const busy = testing === service.id
        return (
          <li key={service.id} className="flex items-center gap-3 px-5 py-3">
            <Icon className={cn("size-[18px] shrink-0", tone)} aria-label={label} />
            <div className="min-w-0 flex-1">
              <p className="text-[15px] font-medium">{service.name}</p>
              {line && (
                <p
                  className={cn(
                    "truncate text-[14px]",
                    state === "failing" ? "text-destructive" : "text-muted-foreground",
                  )}
                >
                  {line}
                </p>
              )}
            </div>
            {state !== "not-set-up" && (
              <Button variant="ghost" size="sm" onClick={() => run(service.id)} disabled={busy}>
                {busy && <LoaderCircle className="animate-spin" />}
                Test
              </Button>
            )}
          </li>
        )
      })}
    </ul>
  )
}
