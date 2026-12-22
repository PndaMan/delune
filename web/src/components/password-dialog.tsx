import { Dialog } from "@base-ui/react/dialog"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { Check, Copy, KeyRound, RotateCw, Share, X } from "lucide-react"
import { useEffect, useState } from "react"

import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { api, errorText, type People, type Person } from "@/lib/api"
import { loadWords, MIN_PASSWORD, threeWords } from "@/lib/passwords"
import { firstName } from "@/lib/roles"
import { canShareText, inviteMessage, resetMessage, type Addresses } from "@/lib/share-message"

const NO_ADDRESSES: Addresses = { public_url: null, navidrome_url: null, ios_app_url: null }

/** The server's addresses, for the share text. Anyone who sees People may read them. */
function useAddresses(): Addresses {
  const settings = useQuery({
    queryKey: ["settings", "server"],
    queryFn: ({ signal }) => api.serverSettings(signal),
  })
  return settings.data ?? NO_ADDRESSES
}

/** The sheet both dialogs use. Its contents unmount on close, and the password with them. */
function Sheet({
  open,
  onClose,
  title,
  children,
}: {
  open: boolean
  onClose: () => void
  title: string
  children: React.ReactNode
}) {
  return (
    <Dialog.Root open={open} onOpenChange={(next) => !next && onClose()}>
      <Dialog.Portal>
        <Dialog.Backdrop className="fixed inset-0 z-50 bg-scrim backdrop-blur-md transition-opacity duration-200 data-ending-style:opacity-0 data-starting-style:opacity-0" />
        <Dialog.Popup className="fixed inset-x-0 bottom-0 z-50 flex max-h-[92dvh] flex-col overflow-y-auto rounded-t-3xl border-t bg-card p-6 outline-none transition-transform duration-200 data-ending-style:translate-y-full data-starting-style:translate-y-full sm:inset-0 sm:m-auto sm:h-fit sm:w-[min(94vw,420px)] sm:rounded-3xl sm:border sm:shadow-[0_40px_120px_-20px_rgb(0_0_0/0.8)] sm:data-ending-style:translate-y-0 sm:data-starting-style:translate-y-0">
          <div className="flex items-center gap-3">
            <Dialog.Title className="min-w-0 flex-1 truncate type-section">{title}</Dialog.Title>
            <Dialog.Close
              aria-label="Close"
              className="flex size-9 items-center justify-center rounded-full text-muted-foreground outline-none hover:bg-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
            >
              <X className="size-4" />
            </Dialog.Close>
          </div>
          {children}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  )
}

/** Three words to start with, a fresh set on demand, or one they type. */
function usePasswordChoice() {
  const [typed, setTyped] = useState<string | null>(null)
  const [words, setWords] = useState("")
  const [list, setList] = useState<string[] | null>(null)
  useEffect(() => {
    let live = true
    void loadWords().then((loaded) => {
      if (!live) return
      setList(loaded)
      setWords(threeWords(loaded))
    })
    return () => {
      live = false
    }
  }, [])
  const password = typed ?? words
  return {
    typed,
    words,
    password,
    valid: password.length >= MIN_PASSWORD,
    regenerate: () => list && setWords(threeWords(list)),
    setTyped,
  }
}

function PasswordPicker({ choice, disabled }: { choice: ReturnType<typeof usePasswordChoice>; disabled: boolean }) {
  if (choice.typed !== null) {
    return (
      <div className="space-y-2">
        <Input
          type="text"
          autoComplete="new-password"
          spellCheck={false}
          autoFocus
          aria-label="Password"
          placeholder={`At least ${MIN_PASSWORD} characters`}
          value={choice.typed}
          disabled={disabled}
          onChange={(e) => choice.setTyped(e.target.value)}
          className="h-10 pointer-coarse:h-11 font-mono"
        />
        <Button type="button" variant="ghost" size="sm" disabled={disabled} onClick={() => choice.setTyped(null)}>
          <RotateCw /> Use words
        </Button>
      </div>
    )
  }
  return (
    <div className="space-y-2">
      <p className="rounded-xl bg-muted/50 px-4 py-3 font-mono type-headline font-normal break-all select-all" aria-label="Password">
        {choice.words || " "}
      </p>
      <div className="flex gap-2">
        <Button type="button" variant="ghost" size="sm" disabled={disabled || !choice.words} onClick={choice.regenerate}>
          <RotateCw /> New words
        </Button>
        <Button type="button" variant="ghost" size="sm" disabled={disabled} onClick={() => choice.setTyped("")}>
          <KeyRound /> Type one
        </Button>
      </div>
    </div>
  )
}

/** What to pass on, shown once, with ways to pass it on. */
function Handoff({ shown, copyText, shareText, onDone }: { shown: string; copyText: string; shareText: string; onDone: () => void }) {
  const [copied, setCopied] = useState(false)
  const [failed, setFailed] = useState(false)
  const share = canShareText(typeof navigator === "undefined" ? undefined : navigator)
  const copy = () => {
    // Only say "Copied" once it really was: the clipboard can be refused.
    navigator.clipboard.writeText(copyText).then(
      () => {
        setFailed(false)
        setCopied(true)
        window.setTimeout(() => setCopied(false), 1500)
      },
      () => setFailed(true),
    )
  }
  return (
    <div className="mt-5 space-y-4">
      <pre className="rounded-xl bg-muted/50 px-4 py-3 font-mono type-body leading-relaxed whitespace-pre-wrap break-all select-all">
        {shown}
      </pre>
      <div className="flex flex-wrap gap-2">
        <Button variant="outline" onClick={copy}>
          {copied ? <Check /> : <Copy />} {copied ? "Copied" : "Copy"}
        </Button>
        {share && (
          <Button
            variant="outline"
            onClick={() => {
              // Closing the share sheet without picking anything rejects; that's fine.
              navigator.share({ text: shareText }).catch(() => {})
            }}
          >
            <Share /> Share
          </Button>
        )}
        <Button className="ml-auto" onClick={onDone}>
          Done
        </Button>
      </div>
      {failed && <p className="type-footnote text-destructive">Couldn't copy</p>}
    </div>
  )
}

/** Reset someone's Navidrome password. Shown only where the server would allow it. */
export function ResetPasswordDialog({ person, open, onClose }: { person: Person; open: boolean; onClose: () => void }) {
  return (
    <Sheet open={open} onClose={onClose} title={`New password for ${firstName(person)}`}>
      <ResetPassword person={person} onClose={onClose} />
    </Sheet>
  )
}

function ResetPassword({ person, onClose }: { person: Person; onClose: () => void }) {
  const choice = usePasswordChoice()
  const addresses = useAddresses()
  const [done, setDone] = useState<{ username: string; password: string } | null>(null)
  // gcTime 0: the password in the request doesn't linger in the mutation cache.
  const reset = useMutation({
    meta: { quiet: true },
    gcTime: 0,
    mutationFn: (password: string) => api.resetPassword(person.username, password),
    onSuccess: (made) => setDone(made),
  })
  const name = firstName(person)

  if (done) {
    const message = resetMessage({
      name,
      username: done.username,
      password: done.password,
      addresses,
      fallbackUrl: window.location.origin,
    })
    return <Handoff shown={done.password} copyText={done.password} shareText={message} onDone={onClose} />
  }
  return (
    <div className="mt-5 space-y-4">
      <PasswordPicker choice={choice} disabled={reset.isPending} />
      {reset.isError && <p className="type-footnote text-destructive">{errorText(reset.error)}</p>}
      <Button
        className="w-full"
        size="lg"
        disabled={!choice.valid || reset.isPending}
        onClick={() => reset.mutate(choice.password)}
      >
        Set password
      </Button>
    </div>
  )
}

/** Make someone a Navidrome account, then pass on how to sign in. Navidrome admins only. */
export function InviteDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const [joined, setJoined] = useState<string | null>(null)
  const close = () => {
    onClose()
    setJoined(null)
  }
  return (
    <Sheet open={open} onClose={close} title={joined ? `${joined}'s in` : "Invite"}>
      <Invite onClose={close} onJoined={setJoined} />
    </Sheet>
  )
}

function Invite({ onClose, onJoined }: { onClose: () => void; onJoined: (name: string) => void }) {
  const client = useQueryClient()
  const choice = usePasswordChoice()
  const addresses = useAddresses()
  const [name, setName] = useState("")
  const [username, setUsername] = useState("")
  const [done, setDone] = useState<{ name: string; username: string; password: string } | null>(null)
  const invite = useMutation({
    meta: { quiet: true },
    gcTime: 0,
    mutationFn: (made: { name: string; username: string; password: string }) =>
      api.invite({ username: made.username, name: made.name || null, password: made.password, email: null }),
    onSuccess: (people, made) => {
      client.setQueryData<People>(["people"], people)
      setDone(made)
      onJoined(made.name.split(/\s+/)[0] || made.username)
    },
  })

  if (done) {
    const message = inviteMessage({
      name: done.name.split(/\s+/)[0] || done.username,
      username: done.username,
      password: done.password,
      addresses,
      fallbackUrl: window.location.origin,
    })
    return <Handoff shown={message} copyText={message} shareText={message} onDone={onClose} />
  }
  const ready = username.trim() !== "" && choice.valid && !invite.isPending
  return (
    <form
      className="mt-5 space-y-3"
      onSubmit={(e) => {
        e.preventDefault()
        if (ready) invite.mutate({ name: name.trim(), username: username.trim(), password: choice.password })
      }}
    >
      <Input
        aria-label="Name"
        placeholder="Name"
        autoComplete="off"
        value={name}
        disabled={invite.isPending}
        onChange={(e) => setName(e.target.value)}
        className="h-10 pointer-coarse:h-11"
      />
      <Input
        aria-label="Username"
        placeholder="Username"
        autoComplete="off"
        autoCapitalize="none"
        spellCheck={false}
        value={username}
        disabled={invite.isPending}
        onChange={(e) => setUsername(e.target.value)}
        className="h-10 pointer-coarse:h-11"
      />
      <PasswordPicker choice={choice} disabled={invite.isPending} />
      {invite.isError && <p className="type-footnote text-destructive">{errorText(invite.error)}</p>}
      <Button type="submit" className="w-full" size="lg" disabled={!ready}>
        Invite
      </Button>
    </form>
  )
}
