import { z } from 'zod';
const feedFilterSchema = z.enum(["all", "following", "team", "records"]);
export type FeedFilter = z.infer<typeof feedFilterSchema>;
const audienceSchema = z.enum(["holding", "branch"]);
export const createStorySchema = z.object({
    title: z.string().trim().min(1).max(80),
    body: z.string().trim().min(1).max(500),
    audience: audienceSchema.default("holding"),
    theme: z.enum(["sage", "sunset", "sky", "plum"]).default("sage"),
});
type SocialComment = {
    id: string;
    postId: string;
    authorId: string;
    authorName: string;
    body: string;
    createdAt: number;
};
export type SocialPost = {
    id: string;
    kind: "team" | "record" | "system";
    authorId: string;
    authorName: string;
    body: string;
    audience: "Holding" | "Branch";
    branchId: string | null;
    linkedRecord: {
        module: string;
        id: string;
        label: string;
    } | null;
    version: number;
    createdAt: number;
    appreciationCount: number;
    commentCount: number;
    appreciated: boolean;
    followed: boolean;
    topics: string[];
    comments: SocialComment[];
};
