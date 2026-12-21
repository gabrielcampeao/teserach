# 0024: The race test matched a hidden element

**Found while:** running the end to end suite on a healthy cluster

## Symptom

`two browsers race for one seat and exactly one wins` failed with a strict mode violation, although the page behaved correctly.

## Root cause

The browser that lost the race showed its message, but the hidden hold panel was still in the document. The locator matched both.

## Fix

The locator only counts visible elements.

## Regression check

The test itself, on both screen sizes.
