# Agent Guidelines

## General
Always use US English when responding to queries or writing documentation.

## Design
Always verify that the technical design matches what is in `docs/design-document.md`. If there is a
conflict with the technical design and the design document, one needs to be updated. Bring this up
as a point to the user and make sure that they choose a suitable course of action.

## Code Development
Always document methods and classes using Rust documentation style. The comments should not be
overly verbose, but should describe methods in human relatable terms so that they can be used by
humans or other agents.

If you modify a function or class that does not have a block-level comment, add a block level comment
describing the class or function as you would if you created the class or function.

## Linear Workflow
- Do **not** mark any Linear ticket/issue as **Done** unless the user explicitly asks to mark it Done.
