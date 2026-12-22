import { useState } from "react";
import type { SyntheticEvent } from "react";

import { SecondaryButton, SubmitButton } from "../components/buttons";
import { Checkbox } from "../components/Checkbox";
import { Field } from "../components/Field";
import { FormError } from "../components/FormError";
import { PasswordField } from "../components/PasswordField";
import { AuthLayout } from "./AuthLayout";
import { EMAIL_MESSAGE, isEmail } from "./email";
import { describeFailure } from "./errors";
import { useSession } from "./session";

export function LoginScreen({ onRegister }: { onRegister: () => void }) {
  const { login } = useSession();
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [keep, setKeep] = useState(true);
  const [errors, setErrors] = useState<{ email?: string; password?: string }>({});
  const [failure, setFailure] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function submit(event: SyntheticEvent) {
    event.preventDefault();
    const found: typeof errors = {};
    if (!email.trim()) found.email = "Enter your email address.";
    else if (!isEmail(email)) found.email = EMAIL_MESSAGE;
    if (!password) found.password = "Enter your password.";
    setErrors(found);
    setFailure(null);
    if (Object.keys(found).length > 0) return;

    setBusy(true);
    try {
      await login({ email: email.trim(), password }, keep);
    } catch (error) {
      setFailure(describeFailure(error));
      setBusy(false);
    }
  }

  return (
    <AuthLayout title="Welcome back" subtitle="Log in to continue to Murmur.">
      <form
        noValidate
        onSubmit={(event) => void submit(event)}
        className="mt-7 flex flex-col gap-4"
      >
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
          autoComplete="current-password"
          value={password}
          error={errors.password}
          onChange={(event) => {
            setPassword(event.target.value);
            setErrors((old) => ({ ...old, password: undefined }));
          }}
        />
        <Checkbox checked={keep} onChange={setKeep}>
          Keep me signed in on this computer
        </Checkbox>
        <FormError message={failure} />
        <SubmitButton busy={busy}>Log in</SubmitButton>
      </form>
      <div className="text-muted text-small my-6 flex items-center gap-3">
        <span className="bg-border h-px flex-1" />
        New to Murmur?
        <span className="bg-border h-px flex-1" />
      </div>
      <SecondaryButton onClick={onRegister}>Create an account</SecondaryButton>
    </AuthLayout>
  );
}
