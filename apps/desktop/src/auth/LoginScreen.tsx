import { useState } from "react";
import type { SyntheticEvent } from "react";

import { AuthLayout, Field, FormError, LinkButton, SubmitButton } from "./AuthLayout";
import { describeFailure } from "./errors";
import { useSession } from "./session";

export function LoginScreen({ onRegister }: { onRegister: () => void }) {
  const { login } = useSession();
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [errors, setErrors] = useState<{ email?: string; password?: string }>({});
  const [failure, setFailure] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function submit(event: SyntheticEvent) {
    event.preventDefault();
    const found: typeof errors = {};
    if (!email.trim()) found.email = "Enter your email address.";
    if (!password) found.password = "Enter your password.";
    setErrors(found);
    setFailure(null);
    if (Object.keys(found).length > 0) return;

    setBusy(true);
    try {
      await login({ email: email.trim(), password });
    } catch (error) {
      setFailure(describeFailure(error));
      setBusy(false);
    }
  }

  return (
    <AuthLayout
      title="Welcome back"
      footer={
        <>
          New to Murmur? <LinkButton onClick={onRegister}>Create an account</LinkButton>
        </>
      }
    >
      <form noValidate onSubmit={(event) => void submit(event)} className="flex flex-col gap-4">
        <Field
          label="Email"
          type="email"
          autoComplete="email"
          value={email}
          error={errors.email}
          onChange={(event) => {
            setEmail(event.target.value);
            setErrors((old) => ({ ...old, email: undefined }));
          }}
        />
        <Field
          label="Password"
          type="password"
          autoComplete="current-password"
          value={password}
          error={errors.password}
          onChange={(event) => {
            setPassword(event.target.value);
            setErrors((old) => ({ ...old, password: undefined }));
          }}
        />
        <FormError message={failure} />
        <SubmitButton busy={busy}>Log in</SubmitButton>
      </form>
    </AuthLayout>
  );
}
