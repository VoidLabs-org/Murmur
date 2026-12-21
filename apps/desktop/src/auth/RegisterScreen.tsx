import { useState } from "react";
import type { SyntheticEvent } from "react";

import { ApiError } from "../http";
import {
  AuthLayout,
  Field,
  FormError,
  LinkButton,
  PasswordField,
  SubmitButton,
} from "./AuthLayout";
import { EMAIL_MESSAGE, isEmail } from "./email";
import { describeFailure } from "./errors";
import {
  characterCount,
  MAX_PASSWORD_LENGTH,
  MIN_PASSWORD_LENGTH,
  passwordStrength,
} from "./password";
import { useSession } from "./session";

const FIELDS = ["username", "display_name", "email", "password"] as const;

type Errors = Partial<
  Record<"username" | "display_name" | "email" | "password" | "confirm", string>
>;

// The same rules as the API, so that most slips show before a request is sent.
function validate(form: {
  username: string;
  displayName: string;
  email: string;
  password: string;
  confirm: string;
}): Errors {
  const errors: Errors = {};
  if (!/^[A-Za-z0-9_.]{3,32}$/.test(form.username))
    errors.username = "Use 3 to 32 letters, digits, underscores or full stops.";
  const nameLength = characterCount(form.displayName.trim());
  if (nameLength < 1 || nameLength > 32) errors.display_name = "Use 1 to 32 characters.";
  if (!isEmail(form.email)) errors.email = EMAIL_MESSAGE;
  const passwordLength = characterCount(form.password);
  if (passwordLength < MIN_PASSWORD_LENGTH)
    errors.password = `Use at least ${MIN_PASSWORD_LENGTH} characters.`;
  else if (passwordLength > MAX_PASSWORD_LENGTH)
    errors.password = `Use at most ${MAX_PASSWORD_LENGTH} characters.`;
  if (form.confirm !== form.password) errors.confirm = "The passwords do not match.";
  return errors;
}

export function RegisterScreen({ onLogin }: { onLogin: () => void }) {
  const { register } = useSession();
  const [username, setUsername] = useState("");
  const [displayName, setDisplayName] = useState("");
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [confirm, setConfirm] = useState("");
  const [errors, setErrors] = useState<Errors>({});
  const [failure, setFailure] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const strength = passwordStrength(password);

  async function submit(event: SyntheticEvent) {
    event.preventDefault();
    setFailure(null);
    const found = validate({ username, displayName, email, password, confirm });
    setErrors(found);
    if (Object.keys(found).length > 0) return;

    setBusy(true);
    try {
      await register({
        username,
        display_name: displayName.trim(),
        email: email.trim(),
        password,
      });
    } catch (error) {
      setBusy(false);
      if (error instanceof ApiError && error.code === "validation_failed") {
        const known = FIELDS.filter((field) => field in error.details);
        if (known.length > 0) {
          setErrors(Object.fromEntries(known.map((field) => [field, error.details[field]])));
        } else {
          setFailure(describeFailure(error));
        }
      } else if (error instanceof ApiError && error.code === "email_taken") {
        setErrors({ email: error.message });
      } else if (error instanceof ApiError && error.code === "username_taken") {
        setErrors({ username: error.message });
      } else {
        setFailure(describeFailure(error));
      }
    }
  }

  return (
    <AuthLayout title="Create your account" subtitle="It takes under a minute.">
      <form
        noValidate
        onSubmit={(event) => void submit(event)}
        className="mt-6 flex flex-col gap-3.5"
      >
        <Field
          label="Username"
          icon="at"
          autoComplete="username"
          value={username}
          error={errors.username}
          onChange={(event) => {
            setUsername(event.target.value);
            setErrors((old) => ({ ...old, username: undefined }));
          }}
        />
        <Field
          label="Display name"
          icon="user"
          autoComplete="nickname"
          value={displayName}
          error={errors.display_name}
          onChange={(event) => {
            setDisplayName(event.target.value);
            setErrors((old) => ({ ...old, display_name: undefined }));
          }}
        />
        <Field
          label="Email"
          icon="mail"
          type="email"
          autoComplete="email"
          value={email}
          error={errors.email}
          onChange={(event) => {
            setEmail(event.target.value);
            setErrors((old) => ({ ...old, email: undefined }));
          }}
        />
        <PasswordField
          label="Password"
          autoComplete="new-password"
          value={password}
          error={errors.password}
          onChange={(event) => {
            setPassword(event.target.value);
            setErrors((old) => ({ ...old, password: undefined }));
          }}
          hint={strength && <StrengthMeter level={strength.level} label={strength.label} />}
        />
        <Field
          label="Confirm password"
          icon="lock"
          type="password"
          autoComplete="new-password"
          value={confirm}
          error={errors.confirm}
          onChange={(event) => {
            setConfirm(event.target.value);
            setErrors((old) => ({ ...old, confirm: undefined }));
          }}
        />
        <FormError message={failure} />
        <SubmitButton busy={busy}>Create account</SubmitButton>
      </form>
      <p className="text-muted mt-5 text-center">
        Already have an account? <LinkButton onClick={onLogin}>Log in</LinkButton>
      </p>
    </AuthLayout>
  );
}

const STRENGTH_COLOURS = ["bg-danger", "bg-idle", "bg-online", "bg-online"] as const;

function StrengthMeter({ level, label }: { level: number; label: string }) {
  return (
    <div>
      <div className="flex gap-1" aria-hidden="true">
        {[1, 2, 3, 4].map((step) => (
          <span
            key={step}
            className={`h-1 flex-1 rounded-full ${step <= level ? STRENGTH_COLOURS[level - 1] : "bg-surface-hover"}`}
          />
        ))}
      </div>
      <p className="text-muted text-small mt-1.5">Strength: {label.toLowerCase()}</p>
    </div>
  );
}
