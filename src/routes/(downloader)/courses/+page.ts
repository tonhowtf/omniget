import { redirect } from "@sveltejs/kit";
import type { PageLoad } from "./$types";

export const load: PageLoad = ({ url }) => {
  const search = url.search || "";
  redirect(307, `/global${search}`);
};
